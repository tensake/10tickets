//! REST operations shared with MCP take their schemas directly from the
//! protocol allowlist. Interactive credentials and uploads stay HTTP-only.
use super::catalog;
use axum::{body::Bytes, http::header, response::IntoResponse};
use serde_json::{Value, json};
use std::sync::OnceLock;

pub(super) async fn document() -> impl IntoResponse {
    // Render only on demand. Keep the serialized bytes, not the JSON tree.
    static SPEC: OnceLock<Bytes> = OnceLock::new();
    let bytes = SPEC.get_or_init(|| Bytes::from(render().to_string()));
    ([(header::CONTENT_TYPE, "application/json")], bytes.clone())
}

#[derive(Clone, Copy)]
enum Access {
    Public,
    Session,
    SessionWrite,
    Project,
    ProjectWrite,
}

impl Access {
    fn security(self) -> Value {
        match self {
            Self::Public => json!([]),
            Self::Session => json!([{"session":[]}]),
            Self::SessionWrite => json!([{"session":[],"csrf":[]}]),
            Self::Project => json!([{"session":[]},{"personalToken":[]}]),
            Self::ProjectWrite => json!([{"session":[],"csrf":[]},{"personalToken":[]}]),
        }
    }
}

use Access::*;

// Account administration is intentionally absent from MCP tool discovery.
const HTTP_ONLY: &[(&str, &str, Access, &str)] = &[
    (
        "presence",
        "Interactive presence heartbeat (1 KiB maximum). Returns visible viewers and expires_in seconds.",
        SessionWrite,
        "project_id ticket_id?",
    ),
    (
        "me",
        "Current user, CSRF token and bootstrap state. Send the session cookie if available.",
        Public,
        "",
    ),
    (
        "bootstrap",
        "Register the first owner using the private setup key.",
        Public,
        "setup_key username password workspace? project? key?",
    ),
    (
        "register",
        "Register without workspace access. A one-use instance code is required unless registration is open.",
        Public,
        "username password invite?",
    ),
    (
        "list_users",
        "List instance accounts and active registration invitations (instance admin only).",
        Session,
        "cursor?",
    ),
    (
        "set_registration",
        "Enable or disable public registration.",
        SessionWrite,
        "registration_open password otp?",
    ),
    (
        "create_registration_invite",
        "Issue a single-use instance registration code.",
        SessionWrite,
        "password otp?",
    ),
    (
        "revoke_registration_invite",
        "Withdraw an instance registration code.",
        SessionWrite,
        "invite_id password otp?",
    ),
    (
        "accept_invite",
        "Register and join a workspace. When registration is closed the issuer must be the instance admin.",
        Public,
        "invite username password",
    ),
    (
        "login",
        "Sign in. Supply otp when TOTP is enabled.",
        Public,
        "username password otp?",
    ),
    (
        "recover_account",
        "Consume a recovery code and invalidate previous credentials.",
        Public,
        "username recovery_code new_password",
    ),
    ("logout", "End the current session.", SessionWrite, ""),
    (
        "update_profile",
        "Edit personal preferences.",
        SessionWrite,
        "display_name? theme? locale? density? snow? avatar? profile_color? photo? navigation?",
    ),
    (
        "list_avatars",
        "Visible profile image versions.",
        Session,
        "",
    ),
    (
        "list_profile_colors",
        "Visible workspace member profile colors.",
        Session,
        "",
    ),
    (
        "get_github_integration",
        "Read GitHub integration settings for a project (admin/owner only).",
        Session,
        "project_id",
    ),
    (
        "configure_github_integration",
        "Configure GitHub webhook and auto-linking for a project (requires password/OTP).",
        SessionWrite,
        "project_id repo? enabled? auto_link_pr? auto_transition? rotate_secret? password otp?",
    ),
    (
        "get_workspace_dashboard",
        "Changes and daily counts for accessible workspace projects.",
        Project,
        "workspace_id exclude_inbox? exclude_docs_and_discussions?",
    ),
    (
        "get_workspace_states",
        "Combined workflow states across visible projects.",
        Project,
        "workspace_id",
    ),
    (
        "list_workspace_tickets",
        "Visible tickets across workspace projects.",
        Project,
        "workspace_id cursor? limit? status? category? type? priority? assignee_id? label? skill? max_minutes? milestone_id? parent_id? q? archived? available? blocked? mine? exclude_done? claimed? current? sort?",
    ),
    (
        "list_workspace_inbox",
        "Visible workspace Inbox messages.",
        Project,
        "workspace_id cursor? limit? status?",
    ),
    (
        "list_workspace_documents",
        "Visible workspace pages.",
        Project,
        "workspace_id cursor? limit? archived?",
    ),
    (
        "list_workspace_discussions",
        "Visible workspace discussions.",
        Project,
        "workspace_id cursor? limit? archived?",
    ),
    (
        "get_dashboard",
        "Recent project changes and daily creation counts.",
        Project,
        "project_id exclude_inbox? exclude_docs_and_discussions?",
    ),
    (
        "change_password",
        "Replace password and rotate recovery code.",
        SessionWrite,
        "password new_password otp?",
    ),
    (
        "begin_totp",
        "Get a short-lived enrolment secret.",
        SessionWrite,
        "password",
    ),
    (
        "enable_totp",
        "Confirm enrolment with an authenticator code.",
        SessionWrite,
        "password otp",
    ),
    (
        "disable_totp",
        "Turn off TOTP and rotate recovery code.",
        SessionWrite,
        "password otp",
    ),
    (
        "list_sessions",
        "List active account sessions.",
        Session,
        "",
    ),
    (
        "revoke_session",
        "Sign out one device.",
        SessionWrite,
        "session_id password otp?",
    ),
    (
        "list_tokens",
        "List personal token metadata, never secrets.",
        Session,
        "",
    ),
    (
        "create_token",
        "Create a named personal token. The secret is shown only once.",
        SessionWrite,
        "label mode password otp?",
    ),
    (
        "revoke_token",
        "Revoke a personal token.",
        SessionWrite,
        "token_id password otp?",
    ),
    (
        "list_invites",
        "List active workspace invitations.",
        Session,
        "workspace_id",
    ),
    (
        "create_invite",
        "Issue a single-use workspace invitation.",
        SessionWrite,
        "workspace_id role? password otp?",
    ),
    (
        "revoke_invite",
        "Withdraw an invitation.",
        SessionWrite,
        "workspace_id invite_id password otp?",
    ),
    (
        "join_workspace",
        "Join a workspace as the current user.",
        SessionWrite,
        "invite",
    ),
    (
        "set_role",
        "Set a member's role.",
        SessionWrite,
        "workspace_id user_id role password otp?",
    ),
    (
        "remove_member",
        "Remove a workspace member.",
        SessionWrite,
        "workspace_id user_id password otp?",
    ),
    (
        "transfer_project",
        "Transfer project ownership at a checked revision.",
        SessionWrite,
        "project_id expected_revision new_owner_id password otp?",
    ),
    (
        "set_project_access",
        "Grant or revoke explicit project access.",
        SessionWrite,
        "workspace_id project_id user_id granted password otp?",
    ),
    (
        "diagnostics",
        "Read project diagnostics as an interactive administrator.",
        Session,
        "project_id",
    ),
    (
        "list_webhooks",
        "List configured project hooks.",
        Session,
        "project_id cursor? limit?",
    ),
    (
        "list_deliveries",
        "Page through a webhook's delivery history.",
        Session,
        "project_id webhook_id cursor? limit?",
    ),
    (
        "create_webhook",
        "Register a signed or Discord embed project webhook with optional event filters.",
        SessionWrite,
        "project_id url format? events? bot_name? avatar_url? password otp?",
    ),
    (
        "update_webhook",
        "Update event filters, bot display name or avatar URL for an active webhook.",
        SessionWrite,
        "project_id webhook_id events? bot_name? avatar_url? password otp?",
    ),
    (
        "disable_webhook",
        "Stop sending to this destination.",
        SessionWrite,
        "project_id webhook_id password otp?",
    ),
    (
        "test_webhook",
        "Enqueue a test delivery.",
        SessionWrite,
        "project_id webhook_id password otp?",
    ),
    (
        "replay_webhook",
        "Request another attempt at a prior delivery.",
        SessionWrite,
        "project_id webhook_id delivery_id password otp?",
    ),
];

fn components() -> Value {
    json!({
        "securitySchemes":{
            "personalToken":{"type":"http","scheme":"bearer","description":"Human-owned personal token, not a session or a JWT."},
            "session":{"type":"apiKey","in":"cookie","name":crate::auth::COOKIE},
            "csrf":{"type":"apiKey","in":"header","name":"X-CSRF-Token","description":"Use csrf returned by me. Only for writes made with a session cookie."}
        },
        "parameters":{"idempotency":{
            "name":"Idempotency-Key","in":"header","schema":{"type":"string","maxLength":128},
            "description":"Optional alternative to the JSON idempotency_key. Reuse for identical requests only. Requires project_id."
        }},
        "schemas":{
            "Result":{"type":"object","description":"Operation result. Entity IDs and revisions are integers. Timestamps are UTC seconds."},
            "Page":{"type":"object","properties":{"items":{"type":"array","items":{"type":"object"}},"next_cursor":{"type":["integer","null"]}},"required":["items"]},
            "Lease":{"type":"object","properties":{"ticket_id":{"type":"integer"},"inbox_id":{"type":"integer"},"claim_id":{"type":"string","description":"Private opaque lease credential"},"expires_at":{"type":"integer"},"revision":{"type":"integer"}},"required":["claim_id","expires_at"]},
            "Ticket":{"type":"object","properties":{
                "id":{"type":"integer"},"key":{"type":"string"},"project_id":{"type":"integer"},"title":{"type":"string"},"revision":{"type":"integer"},
                "status":{"type":"string"},"category":{"type":"string"},"type":{"type":"string"},"available":{"type":"boolean"},"allowed_transitions":{"type":"array","items":{"type":"string"}}
            },"required":["id","key","revision","status"]},
            "Error":{"type":"object","properties":{"error":{"type":"object","properties":{"code":{"type":"string"},"message":{"type":"string"}},"required":["code","message"]}},"required":["error"]}
        },
        "responses":{"failure":{"description":"Validation (400), authentication (401), access or CSRF (403), not found (404), revision, lease or transition conflict (409), rate limit (429) or busy (503).","content":{"application/json":{"schema":{"$ref":"#/components/schemas/Error"}}}}}
    })
}

fn operation(name: &str, summary: &str, access: Access, input: Value) -> Value {
    let result = match name {
        "claim_ticket" | "renew_claim" | "claim_inbox_item" => "Lease",
        "get_ticket" | "update_ticket" | "create_ticket" | "transition_ticket"
        | "archive_ticket" | "restore_ticket" | "link_tickets" | "complete_ticket"
        | "submit_work" => "Ticket",
        "get_changes" | "find_available_work" | "search" => "Page",
        n if n.starts_with("list_") => "Page",
        _ => "Result",
    };
    let mut op = json!({
        "operationId":name,"summary":summary,"security":access.security(),
        "responses":{
            "200":{"description":"Success","content":{"application/json":{"schema":{"$ref":format!("#/components/schemas/{result}")}}}},
            "default":{"$ref":"#/components/responses/failure"}
        }
    });
    if input["properties"].get("idempotency_key").is_some() {
        op["parameters"] = json!([{"$ref":"#/components/parameters/idempotency"}]);
    }
    op["requestBody"] = json!({"required":true,"content":{"application/json":{"schema":input}}});
    op
}

fn render() -> Value {
    let mut paths = json!({
        "/health":{"get":{
            "operationId":"health","summary":"Check the server and database","security":[],
            "responses":{"200":{"description":"Build and schema versions"},"default":{"$ref":"#/components/responses/failure"}}
        }},
        "/api/v1/openapi.json":{"get":{
            "operationId":"openapi","summary":"Retrieve this OpenAPI document","security":[],
            "responses":{"200":{"description":"OpenAPI 3.1 document","content":{"application/json":{"schema":{"type":"object"}}}}}
        }},
        "/api/v1/events":{"get":{
            "operationId":"events","summary":"Subscribe to visible changes","security":Project.security(),
            "description":"Omit cursor to start now. Last-Event-ID wins on reconnect. A reset event ends the stream; recheck access and reload state.",
            "parameters":[
                {"name":"cursor","in":"query","schema":{"type":"integer","minimum":0}},
                {"name":"project_id","in":"query","schema":{"type":"integer"}},
                {"name":"Last-Event-ID","in":"header","schema":{"type":"integer","minimum":0}}
            ],
            "responses":{"200":{"description":"Each data field contains a JSON event; id is the replay cursor.","content":{"text/event-stream":{"schema":{"type":"string"}}}},"default":{"$ref":"#/components/responses/failure"}}
        }},
        "/api/v1/attachments":{"post":{
            "operationId":"upload_attachment","summary":"Stream up to 16 MiB for exactly one ticket, Inbox item or document","security":ProjectWrite.security(),
            "parameters":[
                {"name":"project_id","required":true,"in":"query","schema":{"type":"integer"}},
                {"name":"filename","required":true,"in":"query","schema":{"type":"string","maxLength":240}},
                {"name":"ticket_id","in":"query","schema":{"type":"integer"}},
                {"name":"inbox_id","in":"query","schema":{"type":"integer"}},
                {"name":"document_id","in":"query","schema":{"type":"integer"}},
                {"$ref":"#/components/parameters/idempotency"}
            ],
            "requestBody":{"required":true,"content":{"application/octet-stream":{"schema":{"type":"string","format":"binary"}}}},
            "responses":{"200":{"description":"Uploaded attachment metadata"},"default":{"$ref":"#/components/responses/failure"}}
        }},
        "/api/v1/attachments/{id}":{"get":{
            "operationId":"download_attachment","summary":"Download an authorised file","security":Project.security(),
            "parameters":[{"name":"id","in":"path","required":true,"schema":{"type":"integer"}}],
            "responses":{"200":{"description":"File bytes","content":{"application/octet-stream":{"schema":{"type":"string","format":"binary"}}}},"default":{"$ref":"#/components/responses/failure"}}
        }}
    });
    for spec in catalog::TOOLS {
        let access = if spec.write { ProjectWrite } else { Project };
        let mut op = operation(
            spec.name,
            spec.description,
            access,
            Value::Object(spec.input()),
        );
        op["x-mcp-tool"] = json!(spec.name);
        paths[format!("/api/v1/{}", spec.name)] = json!({"post":op});
    }
    for &(name, summary, access, fields) in HTTP_ONLY {
        let mut input = catalog::schema(fields);
        let fields = &mut input["properties"];
        for key in [
            "password",
            "new_password",
            "setup_key",
            "otp",
            "recovery_code",
            "invite",
        ] {
            if fields.get(key).is_some() {
                fields[key]["writeOnly"] = json!(true);
            }
        }
        if name == "presence" {
            fields["ticket_id"]["type"] = json!(["integer", "null"]);
        }
        if name == "create_token" {
            fields["mode"]["enum"] = json!(["read", "write"]);
        }
        if name == "update_profile" {
            fields["navigation"] = json!({"type":"array","maxItems":64,"items":{"type":"string"}});
            fields["photo"] = json!({"type":["string","null"],"contentEncoding":"base64","contentMediaType":"image/jpeg"});
            fields["locale"]["enum"] = json!(["en", "ru", "ja"]);
            fields["density"]["enum"] = json!(["compact", "comfortable"]);
            fields["snow"]["enum"] = json!(["auto", "on", "off"]);
            fields["profile_color"] = json!({"type":"string","maxLength":7});
        }
        if name == "create_webhook" {
            fields["format"] = json!({"type":"string","enum":["standard","discord"]});
            fields["events"] = json!({"type":"array","items":{"type":"string"}});
        }
        if name == "update_webhook" {
            fields["events"] = json!({"type":"array","items":{"type":"string"}});
        }
        paths[format!("/api/v1/{name}")] = json!({"post":operation(name,summary,access,input)});
    }
    paths["/api/v1/avatar/{user}"] = json!({"get":{"operationId":"get_avatar","summary":"Workspace member thumbnail","security":Session.security(),
        "parameters":[{"name":"user","in":"path","required":true,"schema":{"type":"integer"}}],
        "responses":{"200":{"description":"Profile photo","content":{"image/jpeg":{}}}}}});
    paths["/api/v1/avatar/{user}/public"] = json!({"get":{"operationId":"get_public_avatar","summary":"Webhook-signed author avatar thumbnail for Discord embeds",
        "parameters":[{"name":"user","in":"path","required":true,"schema":{"type":"integer"}}],
        "responses":{"200":{"description":"Signed author avatar JPEG","content":{"image/jpeg":{}}}}}});
    paths["/api/v1/github/webhook/{project}"] = json!({"post":{"operationId":"github_webhook","summary":"Signed GitHub webhook receiver (X-Hub-Signature-256)",
        "parameters":[{"name":"project","in":"path","required":true,"schema":{"type":"integer"}}],
        "responses":{"200":{"description":"Webhook processed"}}}});
    let mut out = json!({
        "openapi":"3.1.0",
        "info":{"title":"10Tickets REST and live events","version":env!("CARGO_PKG_VERSION"),
            "description":"POST an object ({} for no fields). JSON requests: 256 KiB maximum. Use an HTTP bearer token for project operations or a signed-in browser session with the CSRF header on writes. Sensitive operations require password and, if enabled, otp. An x-mcp-tool operation is also available over Streamable HTTP at /mcp."}
    });
    out["components"] = components();
    out["paths"] = paths;
    out
}
