// Settings: every section, the tools, the extension, Safe Browsing and Help.
export const settings = {
  "Updated, but these lists failed: {lists}": "更新しましたが、次のリストは失敗しました: {lists}",
  "Filter lists updated": "フィルタリストを更新しました",
  "Saved on this computer only.": "このコンピュータにだけ保存されます。",
  "Save changes": "変更を保存",

  // Language
  Language: "言語",
  "Interface language": "表示言語（Language）",
  "Same as the system": "システムと同じ",
  "Changes when you save.": "保存すると切り替わります。",

  // Downloads
  "Save videos to": "動画の保存先",
  "Choose…": "選択…",
  "Default quality": "既定の画質",
  "Best available": "利用できる最高画質",
  "Up to 4K (2160p)": "4K（2160p）まで",
  "Up to {p}p": "{p}p まで",
  "Video file type": "動画ファイルの形式",
  "MP4 (plays everywhere)": "MP4（どこでも再生できます）",
  "MKV (keeps every codec)": "MKV（すべてのコーデックを保持）",
  "Audio file type": "音声ファイルの形式",
  "Keep original": "元の形式のまま",
  "Put them inside the video file": "動画ファイルの中に入れる",
  "Save them as .srt files next to the video": "動画と同じ場所に .srt ファイルとして保存する",
  "Only when you choose subtitles for a download. Audio-only downloads always get .srt files.":
    "ダウンロード時に字幕を選んだ場合だけです。音声のみのダウンロードでは常に .srt ファイルになります。",
  "File names": "ファイル名",
  'Title [id] — "Sunset timelapse [a1b2c3].mp4"': "タイトル [ID] —「夕焼けのタイムラプス [a1b2c3].mp4」",
  'Title only — "Sunset timelapse.mp4"': "タイトルのみ —「夕焼けのタイムラプス.mp4」",
  'Channel - title — "Example Studio - Sunset timelapse [a1b2c3].mp4"':
    "チャンネル - タイトル —「Example Studio - 夕焼けのタイムラプス [a1b2c3].mp4」",
  'Date and title — "2026-12-24 Sunset timelapse [a1b2c3].mp4"': "日付とタイトル —「2026-12-24 夕焼けのタイムラプス [a1b2c3].mp4」",
  "Speed limit": "速度制限",
  "No limit": "制限なし",
  "Per download, in bytes per second: 500K, 2M, 1.5M. Leave empty for no limit.":
    "ダウンロードごとの 1 秒あたりのバイト数です（500K、2M、1.5M など）。空欄にすると制限しません。",
  "Proxy for downloads": "ダウンロード用のプロキシ",
  None: "なし",
  "For yt-dlp's downloads: http://, https:// or socks5:// with a host and port. The built-in browser is not affected.":
    "yt-dlp のダウンロードに使います。http://、https://、socks5:// にホストとポートを付けて入力してください。内蔵ブラウザには影響しません。",
  "Downloads at the same time": "同時にダウンロードする数",
  "Copied links": "コピーしたリンク",
  "Offer to download a video link I copy": "動画のリンクをコピーしたらダウンロードを提案する",
  "Checked only when you switch to this app, and only for links to video sites and video files. Off by default.":
    "このアプリに切り替えたときだけ、動画サイトや動画ファイルへのリンクに限って確認します。既定ではオフです。",

  // Browser
  "Show pages": "ページの表示方法",
  "In tabs inside this window": "このウィンドウ内のタブで",
  "In a separate window": "別のウィンドウで",
  "Changing this closes the pages that are open.": "変更すると、開いているページは閉じます。",
  "Remember pages I visit, for address suggestions and the History list": "訪れたページを記録して、アドレスの候補と履歴の一覧に使う",
  "Remove every page from the history? Bookmarks are kept.": "履歴からすべてのページを削除しますか？ブックマークは残ります。",
  "Clear history…": "履歴をクリア…",
  "Home page": "ホームページ",
  '"Download this video" button': "「この動画をダウンロード」ボタン",
  "Show it on videos when the pointer is over them": "ポインタを動画に重ねたときに表示する",
  "Sign-ins for downloads": "ダウンロードに使うサインイン",
  "Use the built-in browser's sign-ins": "内蔵ブラウザのサインインを使う",
  "Don't use any sign-ins": "サインインを使わない",
  "Use {browser}'s sign-ins": "{browser} のサインインを使う",
  "Needed for videos you can only see when signed in. Cookies are passed to yt-dlp for that download only.":
    "サインインしないと見られない動画に必要です。Cookie はそのダウンロードのときだけ yt-dlp に渡します。",

  // Protection
  Protection: "保護",
  "Ads and trackers": "広告とトラッカー",
  "Block them in the built-in browser": "内蔵ブラウザでブロックする",
  "Malware and phishing": "マルウェアとフィッシング",
  "Block known dangerous sites": "既知の危険なサイトをブロックする",
  "Pop-ups": "ポップアップ",
  "Block pop-up windows (you can still open one from the notice)": "ポップアップウィンドウをブロックする（通知から開くこともできます）",
  "Anti-adblock fixes": "広告ブロック対策への対処",
  "Run uBlock-style scriptlets from the lists": "リストにある uBlock 形式のスクリプトレットを実行する",
  "Status: {status}": "状態: {status}",
  'Small scripts that defuse "please disable your ad blocker" walls, from rules in the lists (mostly "uBlock filters" under More lists). They come from uBlock Origin {version}: downloaded once, each file checked against a checksum built into the app, and converted with Deno (Settings → Tools). Off where ads are allowed.':
    "「広告ブロッカーを無効にしてください」という表示を解除する小さなスクリプトで、リストのルール（主に「その他のリスト」の「uBlock filters」）に基づきます。uBlock Origin {version} のものを一度だけダウンロードし、アプリに組み込まれたチェックサムでファイルごとに確認してから、Deno で変換します（設定 → ツール）。広告を許可したサイトではオフになります。",
  "Private DNS": "プライベート DNS",
  "Off (use this computer's DNS)": "オフ（このコンピュータの DNS を使う）",
  "Quad9 (also blocks malware domains)": "Quad9（マルウェアのドメインもブロック）",
  "Mullvad (no logging)": "Mullvad（ログを残さない）",
  "Looks up the sites the built-in browser opens over encrypted DNS-over-HTTPS, so your network can't see or change them. The provider sees them instead. If it can't be reached, pages won't load until you switch it off. Downloads by yt-dlp still use this computer's DNS.":
    "内蔵ブラウザが開くサイトを、暗号化された DNS-over-HTTPS で調べます。ネットワークから見られたり書き換えられたりしなくなる代わりに、プロバイダからは見えます。プロバイダに接続できないときは、オフにするまでページが読み込まれません。yt-dlp のダウンロードには引き続きこのコンピュータの DNS を使います。",
  "Allow ads on": "広告を許可するサイト",
  "Allow pop-ups on": "ポップアップを許可するサイト",
  "One site per line. Its pages can open pop-ups, as new tabs. Dangerous sites are still blocked.":
    "1 行に 1 サイトです。そのサイトのページはポップアップを新しいタブとして開けます。危険なサイトは引き続きブロックされます。",
  "One site per line. Malware blocking still applies there.": "1 行に 1 サイトです。マルウェアのブロックはそこでも有効です。",
  "Filter lists": "フィルタリスト",
  ads: "広告",
  security: "セキュリティ",
  "Update now": "今すぐ更新",
  "Full addresses are checked too: {n} rules in the browser's own content blocker.":
    "完全なアドレスも確認します。ブラウザのコンテンツブロッカーにルールが {n} 個あります。",
  "The browser's content blocker is getting ready.": "ブラウザのコンテンツブロッカーを準備中です。",
  "More lists": "その他のリスト",
  "Regional lists": "地域別のリスト",
  'More lists block more, and can occasionally break a site: use "Allow ads on" for it. New lists are downloaded when you save.':
    "リストを増やすとブロックできるものが増えますが、まれにサイトが正しく動かなくなります。その場合は「広告を許可するサイト」に追加してください。新しいリストは保存時にダウンロードされます。",
  "Download only videos you have the right to save. The Downloader does not remove DRM or other copy protection.":
    "保存する権利のある動画だけをダウンロードしてください。The Downloader は DRM やその他のコピー保護を解除しません。",

  // Tools
  "macOS: brew install yt-dlp · Windows: winget install yt-dlp.yt-dlp · Linux: pipx install yt-dlp":
    "macOS: brew install yt-dlp · Windows: winget install yt-dlp.yt-dlp · Linux: pipx install yt-dlp",
  "macOS: brew install ffmpeg · Windows: winget install Gyan.FFmpeg · Linux: your package manager":
    "macOS: brew install ffmpeg · Windows: winget install Gyan.FFmpeg · Linux: パッケージマネージャを使用",
  "macOS: brew install deno · Windows: winget install DenoLand.Deno · Linux: curl -fsSL https://deno.land/install.sh | sh":
    "macOS: brew install deno · Windows: winget install DenoLand.Deno · Linux: curl -fsSL https://deno.land/install.sh | sh",
  "Download it from github.com/nilaoda/N_m3u8DL-RE/releases and put it on your PATH":
    "github.com/nilaoda/N_m3u8DL-RE/releases からダウンロードし、PATH の通った場所に置いてください",
  "Installed by the app": "アプリがインストール",
  "Found on this computer": "このコンピュータで検出",
  "Your custom path": "指定したパス",
  "Updates available: {names}": "更新があります: {names}",
  "The app's tools are up to date": "アプリのツールは最新です",
  "Removed the app's copy of {name}": "アプリの {name} を削除しました",
  Tools: "ツール",
  "Check for updates": "更新を確認",
  "Look for the tools again": "ツールをもう一度探す",
  "Look again": "もう一度探す",
  " (optional)": "（任意）",
  found: "検出",
  "Not found": "見つかりません",
  "A newer version is available.": "新しいバージョンがあります。",
  "This version has a known security problem, so the app won't use it. Update it, or install the app's own copy, which keeps itself up to date.":
    "このバージョンには既知のセキュリティ上の問題があるため、アプリでは使いません。更新するか、自動で最新に保たれるアプリ専用のコピーをインストールしてください。",
  "This yt-dlp is {n} days old. Sites change often, so old versions stop working. Install the app's own copy, which updates itself.":
    "この yt-dlp は {n} 日前のものです。サイトはよく変わるため、古いバージョンは動かなくなります。自動で更新される、アプリ専用のコピーをインストールしてください。",
  "Last checked for updates {when}": "最後に更新を確認: {when}",

  // App version (appupdate.rs, ADR-0018)
  "App version": "アプリのバージョン",
  Version: "バージョン",
  "Version {version} is available.": "バージョン {version} が公開されています。",
  "You have the latest version.": "最新のバージョンです。",
  "Not checked yet.": "まだ確認していません。",
  "Last checked {when}": "最後の確認: {when}",
  "Check now": "今すぐ確認",
  "Open the release page": "リリースページを開く",
  "New versions": "新しいバージョン",
  "Tell me when a new version of The Downloader is out": "The Downloader の新しいバージョンが出たら知らせる",
  "Checks GitHub once a day. The app only shows a link to the release page: it never downloads or installs an update by itself.":
    "1 日に 1 回 GitHub を確認します。アプリはリリースページへのリンクを表示するだけで、更新を自分でダウンロードしたりインストールしたりすることはありません。",
  "The Downloader {version} is available": "The Downloader {version} が公開されています",
  Update: "更新",
  Reinstall: "再インストール",
  "Install the app's own copy": "アプリ専用のコピーをインストール",
  Install: "インストール",
  "Remove app copy": "アプリのコピーを削除",
  "Custom path to {name}": "{name} のパスを指定",
  "Custom path (leave empty to find it automatically)": "パスを指定（空欄なら自動で探します）",
  Updates: "更新",
  "Keep the app's own yt-dlp up to date (checked weekly)": "アプリの yt-dlp を最新に保つ（毎週確認）",

  // Help
  "Diagnostics copied. They contain no web addresses or file names.": "診断情報をコピーしました。ウェブのアドレスやファイル名は含まれていません。",
  Help: "ヘルプ",
  "Reporting a problem": "問題の報告",
  "Copy diagnostics": "診断情報をコピー",
  "Open log folder": "ログフォルダを開く",
  "Diagnostics list the app and tool versions, your settings and recent errors, with web addresses and file paths removed.":
    "診断情報には、アプリとツールのバージョン、設定、最近のエラーが含まれます。ウェブのアドレスとファイルのパスは取り除かれます。",
  "Crash reports": "クラッシュレポート",
  "Checking…": "確認中…",
  "None saved. The app hasn't crashed.": "保存されたものはありません。アプリはクラッシュしていません。",
  "{n} saved on this computer.": "このコンピュータに {n} 件保存されています。",
  "{n} saved on this computer, the latest {when}.": "このコンピュータに {n} 件保存されています（最新: {when}）。",
  "If the app crashes it writes a report here, with web addresses and file paths removed. Reports are never sent anywhere. Attach one to a bug report if you like. Only the newest 20 are kept.":
    "アプリがクラッシュすると、ウェブのアドレスとファイルのパスを取り除いたレポートをここに書き出します。レポートがどこかに送信されることはありません。必要ならバグ報告に添付してください。保存されるのは新しい 20 件だけです。",

  // Browser extension
  "Browser extension": "ブラウザ拡張機能",
  'Send videos from your usual browser (Chrome, Edge, Brave, Firefox), signed in as you are there. The extension lists the streams a page loads; "Send to The Downloader" opens the pick dialog here.':
    "いつものブラウザ（Chrome、Edge、Brave、Firefox）から、サインインしたままの状態で動画を送れます。拡張機能はページが読み込んだストリームを一覧表示し、「The Downloader に送る」を押すとここで選択画面が開きます。",
  Browsers: "ブラウザ",
  "No supported browser was found.": "対応しているブラウザが見つかりませんでした。",
  connected: "接続済み",
  "not connected": "未接続",
  "Disconnected from {name}": "{name} との接続を解除しました",
  "Connected to {name}": "{name} に接続しました",
  Disconnect: "接続を解除",
  Connect: "接続",
  "Connected to your browsers": "ブラウザに接続しました",
  "Connect all browsers": "すべてのブラウザに接続",
  "Connecting registers this app with the browser, so only The Downloader's own extension can reach it.":
    "接続すると、このアプリがブラウザに登録されます。アプリにアクセスできるのは The Downloader 自身の拡張機能だけです。",
  "The extension": "拡張機能",
  "Show the extension folder": "拡張機能のフォルダを表示",
  'Chrome, Edge, Brave: open chrome://extensions, switch on Developer mode, then "Load unpacked" and choose that folder. Firefox: about:debugging → This Firefox → "Load Temporary Add-on".':
    "Chrome、Edge、Brave: chrome://extensions を開いて「デベロッパー モード」をオンにし、「パッケージ化されていない拡張機能を読み込む」でそのフォルダを選びます。Firefox: about:debugging →「この Firefox」→「一時的なアドオンを読み込む」。",

  // Safe Browsing
  "Key checked with Google and saved in the system's credential store": "キーを Google で確認し、システムの資格情報ストアに保存しました",
  "Key removed": "キーを削除しました",
  "Google Safe Browsing": "Google セーフ ブラウジング",
  "Also check pages with Google Safe Browsing": "Google セーフ ブラウジングでもページを確認する",
  "A key is saved in this computer's credential store.": "このコンピュータの資格情報ストアにキーが保存されています。",
  "Remove key": "キーを削除",
  "Google API key": "Google の API キー",
  "Your Google API key": "お使いの Google API キー",
  "Save key": "キーを保存",
  'Uses your own key, for the Safe Browsing API (non-commercial use only). Create one in the Google Cloud console: a project, the "Safe Browsing API" enabled, then an API key. The key is checked with Google, then kept in this computer\'s credential store (Keychain on macOS), not in the app\'s settings. Google never receives the pages you visit: the app sends short hash prefixes and compares Google\'s answers itself.':
    "Safe Browsing API 用のご自身のキーを使います（非商用のみ）。Google Cloud コンソールでプロジェクトを作成し、「Safe Browsing API」を有効にしてから API キーを作成してください。キーは Google で確認したうえで、アプリの設定ではなくこのコンピュータの資格情報ストア（macOS ではキーチェーン）に保存します。訪れたページが Google に送られることはありません。アプリは短いハッシュの先頭部分だけを送り、Google の回答を自分で照合します。",
};
