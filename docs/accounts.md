# Accounts, access and portable exports

Use JSON POST requests to `/api/v1/<operation>`. The browser UI uses the same
routes. UTC timestamps are Unix seconds. Errors have the form
`{"error":{"code":"forbidden","message":"Permission denied"}}`.
Never send a token, password, setup or recovery code as a query parameter.
Use HTTPS off loopback and configure **TEN_ORIGIN** as the exact externally
visible origin. Reverse proxies must preserve the original Host. Cookies use
HttpOnly, SameSite=Strict, a 14-day expiry, and Secure for HTTPS origins.

## First use and sign-in

1. Generate the initial owner on first startup, never from a default login.
   Read the setup key locally from `$TEN_DATA/setup.key` (defaults to
   `data/setup.key`, generated mode 0600). The application removes the file
   after bootstrap. Operators can supply a random **TEN_SETUP_KEY** via the
   environment instead; use at least 32 random bytes, encoded as hex. Remove
   the override afterwards. Existing users permanently disable bootstrap.
2. `me {}` identifies first use via `bootstrap:true`, or returns the signed-in
   account and a CSRF value. Submit `bootstrap` with `setup_key`, `username`,
   `password`, and optionally `workspace`, `project`, `key` (defaults to TEN).
   Credentials require a 2–48 character username (ASCII letters, digits,
   dot, hyphen, underscore) and 12–256 character password. Keep the returned
   one-time `recovery_code` offline. Passwords use salted Argon2id, 19 MiB,
   two passes and one lane. Only one hash runs at once. Up to ten concurrent
   credential operations are admitted. Repeated credential failures incur
   a one-minute rate limit (12 per account or operation bucket, 40 globally).
3. `login {username,password,otp?}` establishes a new cookie. Send this
   cookie and the `X-CSRF-Token` header from the returned `csrf` on interactive
   writes. `logout {}` invalidates this session. `list_sessions {}` shows
   current and other session IDs; `revoke_session {session_id}` is protected.
4. Protected operations listed below also require the current **password**
   and **otp** if two-factor authentication is on. A used OTP cannot be
   reused: wait for the next 30-second interval. No bearer may manage login
   credentials, issue invitations, or change workspace/project access.
5. `update_profile` can change `display_name`, `locale` (en, ru or ja),
   `density` (compact or comfortable), `theme`, short text `avatar`,
   `snow` (auto, on or off), `navigation` and `photo`. In auto mode, snow appears
   December 14 through January 14 inclusive, using the browser's local date.
   Reduced motion keeps only the snow along the edges of cards and panels.
   The browser generates initials from the display name when
   there is no photo. Navigation is an ordered list of tab IDs.
   Prefix hidden tabs with a minus sign, for example `["tickets","home","-discussion"]`.
   Missing tabs follow in default order. Hiding a tab leaves its permissions unchanged.
   The sidebar collapse state and Board/List view are local to this browser and account.
6. In **Settings → Profile**, choose a PNG, JPEG or WebP file up to 8 MiB.
   The browser crops the center and sends a square thumbnail. The API accepts
   a base64 JPEG up to 192 × 192 pixels in `photo`, or `null` to remove it.
   The server re-encodes the image. Signed-in members of shared workspaces
   can use `list_avatars {}` for image versions and `GET /api/v1/avatar/{user}`
   for the thumbnail. The original file stays on your device.

## Instance registration

The bootstrap account manages the instance in **Settings → Users**. Upgrading
an existing installation assigns this role to the earliest account by ID.
The role grants no additional access to workspace content.

- Public registration starts disabled. The anonymous `me` response includes
  `registration_open`. The signed-in response includes `user.instance_admin`.
- The instance admin can call `list_users {cursor?}` for account names, creation
  times, the public registration setting and active registration code IDs.
  Protected operations include `set_registration {registration_open}`,
  `create_registration_invite {}` and `revoke_registration_invite {invite_id}`.
- Use **Generate registration code** to invite someone to create an account.
  Share the code or link privately. The code expires after 48 hours and can
  be redeemed once. The server stores only its digest. Turning off public
  registration leaves outstanding codes valid until they expire or are revoked.
- On the sign-in page choose **Use invitation code** or **Create account**.
  `register {username,password,invite?}` requires a registration code unless
  public registration is enabled. It creates an account without memberships.
  Users can immediately create a workspace or join one using a workspace invite.

## Two-factor authentication and recovery

- Protected: `begin_totp` returns a private Base32 key and provisioning URI.
  Enter the key in an authenticator. Within 10 minutes, `enable_totp` with
  a fresh six-digit `otp` and the password. Save the **eight** returned
  `recovery_codes`. They replace the previous recovery code. Never paste
  authenticator keys or recovery codes into tickets or send them to a harness.
- Protected: `disable_totp` requires a fresh code and password, and returns
  one **new** `recovery_code`. The old set is invalidated.
- If locked out, `recover_account {username,recovery_code,new_password}`
  disables TOTP, invalidates old recovery codes, all sessions, all tokens
  and outstanding invites created by that account, then returns a replacement
  recovery code. Login again. Protected `change_password {new_password}`
  also revokes sessions, tokens, pending invites and old recovery codes,
  but keeps an active authenticator. Save the returned replacement code.
  Secret-bearing responses are shown once. There is no email reset.
- Database backups contain TOTP keys and may contain configured webhook
  signing keys. Protect data and backup directories as credentials.

## Workspace/project access

A workspace groups projects under one membership list. Any signed-in user
can open **Workspace → Create or join workspace** and create their own workspace
or paste a workspace invitation. Owners, admins and members can create
projects there. Viewers have read access. Private projects require an explicit
grant for regular members and viewers. Switch workspace and project using
the selectors above the sidebar navigation.

- `list_workspaces {}`, `list_projects {workspace_id?}` and
  `list_members {workspace_id}` return `items` and `next_cursor`. Workspace
  admins and owners can pass a `project_id` in the same workspace to
  include each member's effective `project_access` flag. Pass the
  cursor as `cursor` to continue. `limit` is 1–100. `create_workspace {name}`
  creates a workspace and assigns the creator owner. A workspace can have
  multiple owners. Its last owner cannot be removed or demoted.
- Protected: `create_invite {workspace_id,role}` creates a 48-hour,
  single-use invite. Owners can invite admins, members or viewers; admins
  can invite members or viewers. Share the invite privately with the intended
  person. The UI's link puts the code in a URL fragment, not a server query.
  New users call `accept_invite {invite,username,password}` and receive their
  own recovery code. With public registration disabled, only a workspace
  invite issued by the instance admin can also create an account. Existing
  users can call `join_workspace {invite}` regardless of registration policy.
  `list_invites {workspace_id}` shows IDs without returning secret codes;
  protected `revoke_invite {workspace_id,invite_id}` invalidates a pending invite.
- Protected: `set_role {workspace_id,user_id,role}`,
  `remove_member {workspace_id,user_id}`, or
  `set_project_access {workspace_id,user_id,project_id,granted}`.
  Only owners may manage admins or owners. A grant on a private project
  does **not** let a viewer write. Owners and admins always have access
  to all their workspace's projects. Removing membership removes grants.
- `create_project {workspace_id,name,key,private?}` accepts a key beginning
  with a letter, then letters or digits (up to 16). It grants the creator
  access. Members can create projects. Viewers cannot. `get_project {project_id}`
  returns all fields. Owners, admins and a writable project creator can
  `update_project {project_id,expected_revision,...}` with name, description,
  goals, instructions, priorities, constraints, repository or private.
  `list_project_history {project_id,cursor?}` and
  `restore_project {project_id,expected_revision,revision}` recover lost edits
  without reverting current access rules, owner or visibility.
- Protected: `transfer_project {project_id,expected_revision,new_owner_id}`
  can be used by the current project owner or by a workspace owner/admin.
  The new owner must be a current workspace owner, admin or member (not a
  viewer). Transfer adds the incoming person's private project grant and
  leaves the outgoing person's access unchanged. Revoke the previous grant
  separately if needed. Transfer every affected project first before
  removing a project owner, changing their role to viewer, or revoking their
  project grant. Each transfer creates its own project revision.
- Protected: `create_token {label,mode}` uses exactly `read` or `write`
  (read/write). Copy the returned token once. Only its SHA-256 digest is
  retained. `list_tokens {}` includes label, mode and last use (coalesced
  within 30 seconds). Protected `revoke_token {token_id}` immediately
  invalidates the credential but preserves attribution. A token cannot
  exceed current human permissions. Never provide actor IDs or badges
  in a ticket request. See [the MCP guide](mcp.md).

## Portable project export and diagnostics

Call `export_project {"project_id":1,"format":"json","limit":50}` with a
cookie or readable bearer. Save `items`, then pass the **entire**
`next_cursor` object back as `cursor` until it is null. For
`"format":"markdown"`, concatenate `markdown` instead. Text is indented as
code to preserve it without executing pasted markup. Each response contains
up to 100 rows with a 256 KiB soft budget (one larger record can fill a page).
The server checks project visibility on every page. On `stale_revision`,
discard the partial result and restart the export after edits settle.

Export v1 includes current and archived project content, workflow definitions,
milestones, ticket links, inbox sources, reports, docs, discussions, reactions,
comments, attachment metadata/checksums and attributed activity. Treat it as
private; users may have pasted sensitive data. Exports exclude file bytes,
identity credentials, grants, session and lease secrets, webhook configuration
and historical snapshots. Use the cold backup procedure for a complete restore.
`diagnostics {project_id}` is interactive owner/admin only; it checks storage
version, journal mode, foreign keys, FTS5 and project-local record counts.
