// The English source strings are the keys. Project-defined names pass through unchanged.
pub fn translate(en: &'static str) -> &'static str {
    match en {
        "Connect Agent" => "エージェントを接続",
        "Close" => "閉じる",
        "Setup prompt" => "設定用プロンプト",
        "Paste this prompt into a trusted agent with MCP support." => {
            "信頼できる MCP 対応エージェントにこのプロンプトを貼り付けてください。"
        }
        "Copying replaces [TOKEN] with a personal read/write token. The agent can act as you across your projects. Clipboard and chat history may keep a copy." => {
            "コピー時に [TOKEN] を読み書き可能な個人トークンに置き換えます。エージェントは各プロジェクトであなたの権限を使えます。クリップボードやチャットの履歴にトークンが残る場合があります。"
        }
        "Copy requires HTTPS or localhost and clipboard access." => {
            "コピーには HTTPS または localhost とクリップボードへのアクセスが必要です。"
        }
        "Token created. Allow clipboard access and retry, or revoke it in Settings." => {
            "トークンを作成しました。クリップボードへのアクセスを許可して再試行するか、設定で無効にしてください。"
        }
        "Prompt copied. Paste it into your agent." => {
            "コピーしました。エージェントに貼り付けてください。"
        }
        "Revoke in Settings → Authentication" => "設定 → 認証で無効にできます",
        "Copying…" => "コピー中…",
        "Copy again" => "もう一度コピー",
        "Create token & copy prompt" => "トークンを作成してコピー",
        "Snow" => "雪",
        "Use seasonal dates" => "季節に合わせる",
        "Automatic · Dec 14 – Jan 14" => "自動 · 12月14日～1月14日",
        "Back to workspace" => "ワークスペースに戻る",
        "Projects" => "プロジェクト一覧",
        "No projects yet." => "プロジェクトはまだありません。",
        "Invite member" => "メンバーを招待",
        "Project settings" => "プロジェクト設定",
        "Shared" => "共有",
        "Workspace role" => "ワークスペースの権限",
        "Remove this member from the workspace?" => {
            "このメンバーをワークスペースから削除しますか？"
        }
        "No archived ideas." => "アーカイブされたアイデアはありません。",
        "No ideas yet." => "アイデアはまだありません。",
        "Add reaction" => "リアクションを追加",
        "Confirm" => "確定",
        "Details" => "詳細",
        "No description yet." => "説明はまだありません。",
        "Choose a reaction" => "リアクションを選択",
        "All projects" => "すべてのプロジェクト",
        "Choose a project" => "プロジェクトを選択",
        "Choose a project first." => "先にプロジェクトを選択してください。",
        "Ideas are visible to everyone in this workspace." => {
            "アイデアはこのワークスペースの全員に公開されます。"
        }
        "Workspace ideas · visible to everyone, one per line" => {
            "ワークスペースのアイデア（全員に公開、1行に1件）"
        }
        "Mark all as read" => "すべて既読にする",
        " · This session" => " · このセッション",
        "A workspace groups projects and their members. Create your own or use an invitation to join a team." => {
            "ワークスペースはプロジェクトとメンバーをまとめる場所です。自分で作成するか、招待を受けてチームに参加できます。"
        }
        "Acceptance criteria" => "受け入れ条件",
        "Access" => "アクセス権",
        "Action" => "操作",
        "Active claim · " => "担当中 · ",
        "Active invites" => "有効な招待",
        "Add" => "追加",
        "Add idea" => "アイデアを追加",
        "Add link" => "リンクを追加",
        "Add milestone" => "マイルストーンを追加",
        "Add ticket" => "チケットを追加",
        "Add to inbox" => "受信箱に追加",
        "Admin" => "管理者",
        "Agent instructions & conventions" => "エージェントへの指示と規約",
        "Agent label" => "エージェント名",
        "All messages" => "すべてのメッセージ",
        "All notifications" => "すべての通知",
        "All statuses" => "すべてのステータス",
        "Allow public registration" => "一般登録を許可",
        "Allowed destinations, comma separated" => "許可する送信先（カンマ区切り）",
        "Also in Trash" => "ゴミ箱内のその他の項目",
        "Appearance" => "外観",
        "Apply" => "適用",
        "Apply change" => "変更を適用",
        "Archive" => "アーカイブ",
        "Archive comment" => "コメントをアーカイブ",
        "Archived" => "アーカイブ済み",
        "Ask a project admin to restore the Idea ticket type in Project." => {
            "プロジェクト管理者に「プロジェクト」でチケットの種類「アイデア」を復元するよう依頼してください。"
        }
        "Assignee" => "担当者",
        "Attachments" => "添付ファイル",
        "Authentication" => "認証",
        "Authenticator key" => "認証アプリのキー",
        "Back" => "戻る",
        "Back to inbox" => "受信箱に戻る",
        "Back to list" => "リストに戻る",
        "Back to sign in" => "ログインに戻る",
        "Back to tickets" => "チケットに戻る",
        "Backlog" => "バックログ",
        "Blocked" => "ブロック中",
        "Blocked by" => "ブロック元",
        "Blocks" => "ブロック先",
        "Board" => "ボード",
        "Board columns" => "ボードの列",
        "Browser storage unavailable. This claim will be lost on refresh." => {
            "ブラウザーのストレージが利用できません。再読み込みすると担当情報が失われます。"
        }
        "Bug" => "バグ",
        "Cancel" => "キャンセル",
        "Cancelled" => "キャンセル済み",
        "Cannot reach the server. Check the connection and try again." => {
            "サーバーに接続できません。接続を確認して再試行してください。"
        }
        "Capture a conversation" => "会話を記録",
        "Capture a suggestion here. When it’s ready for work, open it and change its type to Task and its status to Ready." => {
            "提案をここに記録しましょう。作業を始めるときは、開いて種類を「タスク」、ステータスを「着手可能」に変更してください。"
        }
        "Category" => "カテゴリー",
        "Changes not saved" => "変更は保存されていません",
        "Changes save automatically" => "変更は自動的に保存されます",
        "Check the form fields." => "入力内容を確認してください。",
        "Check your username, password and one-time code." => {
            "ユーザー名、パスワード、ワンタイムコードを確認してください。"
        }
        "Child" => "子",
        "Choose a valid PNG, JPEG or WebP up to 8 MB." => {
            "8 MB 以下の有効な PNG、JPEG、WebP を選択してください。"
        }
        "Choose document" => "ドキュメントを選択",
        "Choose file" => "ファイルを選択",
        "Choose photo · PNG, JPEG or WebP up to 8 MB" => {
            "写真を選択（PNG、JPEG、WebP、8 MB 以下）"
        }
        "Choose ticket" => "チケットを選択",
        "Claim" => "担当する",
        "Claim a ready ticket to record progress." => {
            "着手可能なチケットを担当して進捗を記録しましょう。"
        }
        "Claim expired · " => "担当期限切れ · ",
        "Claimed tickets" => "担当中のチケット",
        "Claims reserve work. Reports are self-reported; live agent status is unknown." => {
            "担当を引き受けると作業を確保できます。進捗は自己申告で、エージェントの稼働状況は確認できません。"
        }
        "Clear filter" => "フィルターを解除",
        "Close choices" => "選択肢を閉じる",
        "Close navigation" => "ナビゲーションを閉じる",
        "Colour" => "色",
        "Comfortable" => "標準",
        "Comment" => "コメント",
        "Comments" => "コメント",
        "Compact" => "コンパクト",
        "Complete" => "完了する",
        "Connecting" => "接続中",
        "Constraints" => "制約",
        "Copy this now. It won’t be shown again." => {
            "今すぐコピーしてください。再表示はできません。"
        }
        "Create" => "作成",
        "Create account" => "アカウントを作成",
        "Create and manage invites" => "招待の作成と管理",
        "Create or join workspace" => "ワークスペースの作成・参加",
        "Create project" => "プロジェクトを作成",
        "Create ticket" => "チケットを作成",
        "Create token" => "トークンを作成",
        "Create webhook" => "Webhook を作成",
        "Create workspace" => "ワークスペースを作成",
        "Create your workspace" => "ワークスペースを作成",
        "Current" => "現在",
        "Cleared" => "クリア済み",
        "Current parent" => "現在の親",
        "Current tickets" => "現在のチケット",
        "Decision" => "決定事項",
        "Delivered" => "配信済み",
        "Delivery history" => "配信履歴",
        "Density" => "表示密度",
        "Description" => "説明",
        "Description · Markdown" => "説明（Markdown）",
        "Details (optional)" => "詳細（任意）",
        "Diagnostics" => "診断",
        "Disable" => "無効にする",
        "Disable 2FA" => "二要素認証を無効にする",
        "Disable this endpoint and cancel pending deliveries?" => {
            "このエンドポイントを無効にし、保留中の配信をキャンセルしますか？"
        }
        "Disabled" => "無効",
        "Discussions" => "ディスカッション",
        "Dismiss" => "閉じる",
        "Discord integration" => "Discord 連携",
        "Discord webhook URL" => "Discord Webhook URL",
        "Bot display name" => "ボットの表示名",
        "Avatar image URL · HTTPS" => "アバター画像 URL (HTTPS)",
        "Embed avatar preview" => "埋め込みアバターのプレビュー",
        "Add Discord webhook" => "Discord Webhook を追加",
        "No Discord webhooks configured yet." => "Discord Webhook はまだ設定されていません。",
        "Events to send" => "送信するイベント",
        "All events" => "すべてのイベント",
        "Ticket created" => "チケットの作成",
        "Ticket updated & status changed" => "チケットの更新とステータス変更",
        "Ticket completed & submitted" => "チケットの完了と提出",
        "Ticket claimed & released" => "担当の開始と解除",
        "Progress, blockers & handoffs" => "進捗・障害・引き継ぎ",
        "Project & milestones" => "プロジェクトとマイルストーン",
        "Edit events & avatar" => "イベントとアバターを編集",
        "Edit events" => "イベントを編集",
        "Save changes" => "変更を保存",
        "Display name" => "表示名",
        "Docs" => "ドキュメント",
        "Document" => "ドキュメント",
        "Documentation" => "ドキュメント整備",
        "Documents" => "ドキュメント",
        "Done" => "完了",
        "Download failed." => "ダウンロードに失敗しました。",
        "Drag tabs or use the arrows to reorder them. Uncheck a tab to hide it." => {
            "タブをドラッグするか、矢印で並べ替えます。チェックを外すと非表示になります。"
        }
        "Due " => "期限 ",
        "Due date" => "期限日",
        "Due date · UTC" => "期限日（UTC）",
        "Duplicate" => "重複",
        "Each code creates one account and expires in 48 hours. Use Invites to grant access to a workspace." => {
            "各コードでアカウントを1件作成できます。有効期限は48時間です。ワークスペースへのアクセスは「招待」で付与します。"
        }
        "Each code works once and expires in 48 hours. Confirm with your password to generate one." => {
            "コードは48時間以内に1回のみ使用できます。発行するにはパスワードを入力してください。"
        }
        "Edit" => "編集",
        "Edit overview & instructions" => "概要と指示を編集",
        "Edit ticket" => "チケットを編集",
        "Enable 2FA" => "二要素認証を有効にする",
        "Enter a search term above." => "上の欄に検索語を入力してください。",
        "Enter the key from your server’s setup.key file or TEN_SETUP_KEY." => {
            "サーバーの setup.key ファイルまたは TEN_SETUP_KEY のキーを入力してください。"
        }
        "Epic" => "エピック",
        "Estimate · min" => "見積もり（分）",
        "Events" => "イベント",
        "Evidence" => "根拠",
        "Existing users can join from Workspace. When registration is closed, only invites from the instance admin can also create accounts." => {
            "既存ユーザーは「ワークスペース」から参加できます。一般登録が無効の場合、アカウントの作成にはインスタンス管理者からの招待が必要です。"
        }
        "Expires" => "有効期限",
        "Expires " => "有効期限 ",
        "Export exceeds 64 MiB. Use the paginated API." => {
            "エクスポートが 64 MiB を超えています。ページ分割対応の API をご利用ください。"
        }
        "Export project" => "プロジェクトをエクスポート",
        "Failed" => "失敗",
        "Fallback initials or emoji" => "代替のイニシャルまたは絵文字",
        "Feature" => "機能",
        "Filter" => "絞り込む",
        "Filter tickets" => "チケットを絞り込む",
        "Filter tickets…" => "チケットを絞り込む…",
        "Filters" => "フィルター",
        "Find archived comments and attachments on the original item." => {
            "アーカイブしたコメントと添付ファイルは元の項目で確認できます。"
        }
        "First project" => "最初のプロジェクト",
        "Forgot password?" => "パスワードをお忘れですか？",
        "Generate invite code" => "招待コードを発行",
        "Generate registration code" => "登録コードを発行",
        "Get authenticator key" => "認証アプリのキーを取得",
        "Goals" => "目標",
        "GitHub integration" => "GitHub 連携",
        "GitHub webhook secret" => "GitHub Webhook シークレット",
        "GitHub repository (owner/repo or URL)" => "GitHub リポジトリ (owner/repo または URL)",
        "Enable GitHub webhook" => "GitHub Webhook を有効にする",
        "Auto-link PRs, commits and issues" => "PR・コミット・Issue を自動リンク",
        "Auto-move tickets to Review on PR open and Done on merge" => {
            "PR 作成時にレビュー、マージ時に完了へ自動移動"
        }
        "Rotate webhook signing secret" => "Webhook 署名シークレットを再生成",
        "Save GitHub settings" => "GitHub 設定を保存",
        "Enabled" => "有効",
        "Merged" => "マージ済み",
        "Open" => "オープン",
        "Draft" => "ドラフト",
        "Closed" => "クローズ",
        "Commit" => "コミット",
        "Link PR or commit" => "PR またはコミットをリンク",
        "Link to ticket" => "チケットにリンク",
        "No pull requests or commits linked yet." => "リンクされた PR やコミットはまだありません。",
        "Suggested branch name" => "推奨ブランチ名",
        "Copy branch name" => "ブランチ名をコピー",
        "Grant project access" => "プロジェクトへのアクセスを許可",
        "Hand off" => "引き継ぐ",
        "Harnesses act as you. Their actions show your name and token label." => {
            "外部ツールはあなたの権限で操作します。操作にはあなたの名前とトークン名が表示されます。"
        }
        "High" => "高",
        "History" => "履歴",
        "History & restore" => "履歴と復元",
        "Home" => "ホーム",
        "Icon" => "アイコン",
        "Idea" => "アイデア",
        "Idea title" => "アイデアのタイトル",
        "Ideas" => "アイデア",
        "Ideas, one title per line" => "アイデア（1行に1件）",
        "Improvement" => "改善",
        "In progress" => "進行中",
        "Inbox" => "受信箱",
        "Inbox status" => "受信箱のステータス",
        "Includes attachment metadata, not file contents. Stay here until the download starts." => {
            "添付ファイルのメタデータのみが含まれます。ダウンロードが始まるまでこの画面でお待ちください。"
        }
        "Initial status" => "初期ステータス",
        "Inspect" => "詳細を見る",
        "Instance admin" => "インスタンス管理者",
        "Instance registration" => "インスタンスの登録設定",
        "Instructions" => "指示",
        "Invitation code" => "招待コード",
        "Invitation code (optional)" => "招待コード（任意）",
        "Invitation code or link" => "招待コードまたはリンク",
        "Invitation link" => "招待リンク",
        "Invite as" => "招待時の権限",
        "Invite only" => "招待制",
        "Invite to " => "招待先 · ",
        "Invites" => "招待",
        "Items created" => "作成された項目",
        "I’ve saved it" => "保存しました",
        "Join workspace" => "ワークスペースに参加",
        "Key" => "キー",
        "Label" => "ラベル",
        "Labels, comma separated" => "ラベル（カンマ区切り）",
        "Labels, dates, parent and links" => "ラベル・日付・親・リンク",
        "Language" => "言語",
        "Last 14 days · UTC" => "過去14日間（UTC）",
        "Last used: " => "最終使用日時 · ",
        "Link a page with [[doc:12]]." => "[[doc:12]] でページにリンクできます。",
        "Link existing tickets" => "既存のチケットを関連付ける",
        "Links" => "リンク",
        "Links & backlinks" => "リンクと被リンク",
        "Links, one per line" => "リンク（1行に1件）",
        "List" => "リスト",
        "Live" => "接続中",
        "Loading" => "読み込み中",
        "Low" => "低",
        "Mark read" => "既読にする",
        "Member" => "メンバー",
        "Mention" => "メンション",
        "Mentions & replies" => "メンションと返信",
        "Mentions, replies and reactions to your comments will appear here." => {
            "メンションや、あなたのコメントへの返信とリアクションがここに表示されます。"
        }
        "Message · @mention" => "メッセージ · @メンション",
        "Milestone" => "マイルストーン",
        "Milestones" => "マイルストーン",
        "More" => "さらに表示",
        "Move down" => "下に移動",
        "Move existing tickets and remove?" => "既存のチケットを移動して削除しますか？",
        "Move tickets to" => "チケットの移動先",
        "Move up" => "上に移動",
        "My tickets" => "自分のチケット",
        "Name" => "名前",
        "New changes. Save your edits before reloading." => {
            "新しい変更があります。再読み込みの前に編集内容を保存してください。"
        }
        "New criteria, one per line" => "新しい条件（1行に1件）",
        "New idea" => "新しいアイデア",
        "New project" => "新しいプロジェクト",
        "New project owner" => "新しいプロジェクト所有者",
        "New recovery code" => "新しい復旧コード",
        "New ticket" => "新しいチケット",
        "Newest" => "新しい順",
        "Next 60" => "次の60件",
        "Next steps for handoff" => "引き継ぎ後の手順",
        "No active claims." => "担当中のチケットはありません。",
        "No archived comments." => "アーカイブ済みのコメントはありません。",
        "No changes yet." => "変更はまだありません。",
        "No deliveries yet." => "配信はまだありません。",
        "No ideas in this view. Use New idea to add one." => {
            "アイデアはありません。「新しいアイデア」から追加できます。"
        }
        "No matches." => "該当する項目がありません。",
        "No messages to triage." => "振り分け待ちのメッセージはありません。",
        "No messages yet." => "メッセージはまだありません。",
        "No milestone" => "マイルストーンなし",
        "No open tickets." => "未完了のチケットはありません。",
        "No results." => "検索結果はありません。",
        "No tickets in this view." => "表示するチケットはありません。",
        "No tickets ready to claim." => "担当できるチケットはありません。",
        "No unread notifications." => "未読の通知はありません。",
        "No unused codes." => "未使用のコードはありません。",
        "None" => "なし",
        "Normal" => "通常",
        "Not found, or you no longer have access." => "見つからないか、アクセス権がありません。",
        "Notes" => "メモ",
        "Nothing here yet." => "項目はまだありません。",
        "Notifications" => "通知",
        "Oldest" => "古い順",
        "One-time code" => "ワンタイムコード",
        "Order" => "順序",
        "Outgoing webhooks" => "送信 Webhook",
        "Owner" => "所有者",
        "Page" => "ページ",
        "Parent" => "親",
        "Parent page" => "親ページ",
        "Parent ticket" => "親チケット",
        "Password" => "パスワード",
        "Password · 12+ characters" => "パスワード（12文字以上）",
        "Paste the original text" => "元のテキストを貼り付け",
        "Personal token" => "個人トークン",
        "Personal tokens" => "個人トークン",
        "Preparing export" => "エクスポートを準備中",
        "Preview" => "プレビュー",
        "Previous" => "前へ",
        "Priorities" => "優先度",
        "Priority" => "優先度",
        "Priority for selection" => "選択した項目の優先度",
        "Private project" => "非公開プロジェクト",
        "Process & link" => "処理して関連付ける",
        "Processed" => "処理済み",
        "Processing" => "処理中",
        "Profile" => "プロフィール",
        "Profile color" => "プロフィールカラー",
        "Theme default" => "テーマの既定値",
        "Custom color" => "カスタムカラー",
        "Custom" => "カスタム",
        "Profile saved" => "プロフィールを保存しました",
        "Progress" => "進捗",
        "Project" => "プロジェクト",
        "Project history" => "プロジェクト履歴",
        "Project key" => "プロジェクトキー",
        "Project name" => "プロジェクト名",
        "Project owner" => "プロジェクト所有者",
        "Public" => "一般公開",
        "Public registration lets anyone create an account. New accounts start without workspace access." => {
            "一般登録を許可すると誰でもアカウントを作成できます。新しいアカウントにはワークスペースへのアクセス権はありません。"
        }
        "Queued" => "待機中",
        "Reaction" => "リアクション",
        "Read only" => "読み取り専用",
        "Read/write" => "読み書き",
        "Ready" => "着手可能",
        "Ready tickets, one title per line" => "着手可能なチケット（1行に1件）",
        "Ready to claim" => "担当可能",
        "Recent changes" => "最近の変更",
        "Reconnecting" => "再接続中",
        "Recover your account" => "アカウントの復旧",
        "Recovery code" => "復旧コード",
        "Recovery codes" => "復旧コード",
        "Registration codes" => "登録コード",
        "Registration is by invitation. Ask the instance admin for a code." => {
            "登録は招待制です。インスタンス管理者にコードをリクエストしてください。"
        }
        "Related" => "関連",
        "Relation" => "関係",
        "Release" => "担当を解除",
        "Reload" => "再読み込み",
        "Remap & delete" => "割り当てを変更して削除",
        "Remove" => "削除",
        "Remove member" => "メンバーを削除",
        "Remove photo" => "写真を削除",
        "Renew" => "延長",
        "Replace existing entry?" => "既存の項目を置き換えますか？",
        "Replace the existing claim?" => "現在の担当を引き継ぎますか？",
        "Replay delivery" => "再配信",
        "Reply" => "返信",
        "Reply to #" => "返信先 #",
        "Report" => "報告",
        "Report blocker" => "障害を報告",
        "Reports & handoffs" => "報告と引き継ぎ",
        "Repository" => "リポジトリ",
        "Repository URL" => "リポジトリ URL",
        "Research" => "調査",
        "Reset filters" => "フィルターをリセット",
        "Restore" => "復元",
        "Restore comment" => "コメントを復元",
        "Restore defaults" => "初期設定に戻す",
        "Restore this version" => "このバージョンを復元",
        "Restore ticket" => "チケットを復元",
        "Restore version" => "バージョンを復元",
        "Review" => "レビュー",
        "Revoke" => "取り消す",
        "Revoke project access" => "プロジェクトへのアクセスを取り消す",
        "Role or access change" => "役割・アクセス権の変更",
        "Save" => "保存",
        "Save a suggestion in Ideas." => "提案をアイデアに保存しましょう。",
        "Save as" => "名前を付けて保存",
        "Save current filters" => "現在のフィルターを保存",
        "Save description" => "説明を保存",
        "Save profile" => "プロフィールを保存",
        "Save project" => "プロジェクトを保存",
        "Save registration settings" => "登録設定を保存",
        "Save ticket" => "チケットを保存",
        "Saved in this browser only" => "このブラウザーにのみ保存",
        "Saving…" => "保存中…",
        "Search" => "検索",
        "Search all projects" => "すべてのプロジェクトを検索",
        "Search by name…" => "名前で検索…",
        "Sections" => "セクション",
        "Select" => "選択",
        "Send a test" => "テストを送信",
        "Sending" => "送信中",
        "Sends signed project events to this HTTPS endpoint. Never put credentials in the URL." => {
            "署名付きのプロジェクトイベントをこの HTTPS エンドポイントに送信します。URL に認証情報を含めないでください。"
        }
        "Sessions" => "セッション",
        "Settings" => "設定",
        "Setup key" => "セットアップキー",
        "Show archived" => "アーカイブを表示",
        "Show/hide archived" => "アーカイブの表示切り替え",
        "Sidebar" => "サイドバー",
        "Sign in" => "ログイン",
        "Sign in again or check your credentials." => {
            "再度ログインするか、認証情報を確認してください。"
        }
        "Sign out" => "ログアウト",
        "Signing secret" => "署名用シークレット",
        "Skip to content" => "コンテンツへ移動",
        "Someone edited this item. Copy your changes before reloading." => {
            "ほかのユーザーが編集しました。再読み込みする前に変更内容をコピーしてください。"
        }
        "Sort order" => "並べ替え",
        "Source" => "ソース",
        "Source message" => "元のメッセージ",
        "Status" => "ステータス",
        "Submit" => "送信",
        "Table" => "表",
        "Take over" => "担当を引き継ぐ",
        "Task" => "タスク",
        "Templates" => "テンプレート",
        "The request could not be completed." => "リクエストを完了できませんでした。",
        "Theme" => "テーマ",
        "This change isn’t allowed by the workflow." => {
            "この変更はワークフローで許可されていません。"
        }
        "This claim has expired or another session holds it. Check the latest activity." => {
            "担当期限が切れたか、別のセッションが作業を確保しています。最新のアクティビティを確認してください。"
        }
        "Ticket" => "チケット",
        "Ticket types" => "チケットの種類",
        "Ticket view" => "チケットの表示形式",
        "Tickets" => "チケット",
        "Title" => "タイトル",
        "Title (optional)" => "タイトル（任意）",
        "Toggle sidebar" => "サイドバーの切り替え",
        "Too many requests. Please try again shortly." => {
            "リクエストが多すぎます。しばらくしてから再試行してください。"
        }
        "Transfer project" => "プロジェクトを移管",
        "Transfer project ownership" => "プロジェクトの所有権を移管",
        "Transfer this project? Previous access grants will remain." => {
            "このプロジェクトを移管しますか？ 既存のアクセス権は維持されます。"
        }
        "Trash" => "ゴミ箱",
        "Try again" => "再試行",
        "Two-factor sign-in" => "二要素認証",
        "Type" => "種類",
        "Unable to save in this browser." => "このブラウザーに保存できません。",
        "Unassigned" => "未割り当て",
        "Unlink" => "リンクを解除",
        "Unprocessed" => "未処理",
        "Updated" => "更新日",
        "Upload failed. Check size and access." => {
            "アップロードできませんでした。サイズとアクセス権を確認してください。"
        }
        "Upload file" => "ファイルをアップロード",
        "Screenshots & attachments" => "スクリーンショットと添付ファイル",
        "Choose files" => "ファイルを選択",
        "Add screenshots or files" => "スクリーンショットやファイルを追加",
        "Uploading attachments…" => "添付ファイルをアップロード中…",
        "Drop screenshots or files to attach to this ticket" => {
            "スクリーンショットやファイルをドロップしてこのチケットに添付"
        }
        "Drop screenshots or files here, paste with Ctrl+V, or choose files" => {
            "ここにドロップ、Ctrl+V で貼り付け、またはファイルを選択"
        }
        "Drag and drop screenshots or files here, or paste from clipboard (Ctrl+V)." => {
            "スクリーンショットやファイルをドラッグ＆ドロップ、またはクリップボードから貼り付け (Ctrl+V) できます。"
        }
        "Ticket created, but some attachments failed to upload." => {
            "チケットは作成されましたが、一部の添付ファイルのアップロードに失敗しました。"
        }
        "Urgent" => "緊急",
        "Use a one-time code" => "ワンタイムコードを使う",
        "Use invitation code" => "招待コードを使う",
        "Username" => "ユーザー名",
        "Users" => "ユーザー",
        "Viewer" => "閲覧者",
        "Viewers can read shared projects. Ask a workspace admin for access to more projects." => {
            "閲覧者は共有されたプロジェクトを閲覧できます。ほかのプロジェクトへのアクセスはワークスペース管理者にご相談ください。"
        }
        "Views" => "ビュー",
        "Workflow" => "ワークフロー",
        "Workspace" => "ワークスペース",
        "Workspace members" => "ワークスペースのメンバー",
        "Workspace name" => "ワークスペース名",
        "Workspace navigation" => "ワークスペースのナビゲーション",
        "You don’t have permission for that action." => "この操作を行う権限がありません。",
        "online in project" => "プロジェクトに接続中",
        "viewing this ticket" => "このチケットを閲覧中",
        _ => en,
    }
}
