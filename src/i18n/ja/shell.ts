// The app shell: sidebar, notifications, error screen, tool setup, shared
// formatting and the store's notifications.
export const shell = {
  // Sidebar
  Main: "メイン",
  Link: "リンク",
  Browser: "ブラウザ",
  Downloads: "ダウンロード",
  Settings: "設定",
  ", {n} in progress": "、進行中 {n} 件",
  ", {n} found on this page": "、このページで {n} 件検出",
  ", a required tool is missing": "、必要なツールがありません",
  "{n} blocked": "{n} 件ブロック",
  "Shield starting…": "保護を準備中…",

  // Notifications
  Notifications: "通知",
  "Dismiss notification": "通知を閉じる",
  "{text}. {label} is available in the notification.": "{text}。通知から「{label}」を選べます。",
  View: "表示",

  // Error screen
  "Something went wrong": "問題が発生しました",
  "The window hit an error and can't carry on. Downloads that were running keep going in the background, and reloading the window brings you back to them.":
    "ウィンドウでエラーが発生し、続行できません。実行中のダウンロードはバックグラウンドで続いています。ウィンドウを再読み込みすると元の画面に戻ります。",
  "A crash report was saved on this computer. It is never sent anywhere.":
    "クラッシュレポートをこのコンピュータに保存しました。どこにも送信されません。",
  "Reload window": "ウィンドウを再読み込み",
  "Open crash folder": "クラッシュフォルダを開く",

  // Tool install progress
  Downloading: "ダウンロード中",
  "Checking the download": "ダウンロードを確認中",
  Unpacking: "展開中",
  Installed: "インストール済み",
  Failed: "失敗",
  " ({part} of {parts})": "（{part}/{parts}）",
  "Installing {tool}": "{tool} をインストール中",
  " · {done} of {total}": " · {done} / {total}",

  // First-run tool setup
  "One more step: get the download tools": "あと一歩: ダウンロード用のツールを入手しましょう",
  "The Downloader uses {tools} to fetch and join videos, and it isn't on this computer yet. The app can download the official builds for you and check each one against its published checksum. About 100–200 MB, depending on your system.":
    "The Downloader は動画の取得と結合に {tools} を使いますが、このコンピュータにはまだありません。アプリが公式ビルドをダウンロードし、公開されているチェックサムでひとつずつ確認します。システムによって約 100〜200 MB です。",
  "The Downloader uses {tools} to fetch and join videos, and they aren't on this computer yet. The app can download the official builds for you and check each one against its published checksum. About 100–200 MB, depending on your system.":
    "The Downloader は動画の取得と結合に {tools} を使いますが、このコンピュータにはまだありません。アプリが公式ビルドをダウンロードし、公開されているチェックサムでひとつずつ確認します。システムによって約 100〜200 MB です。",
  Waiting: "待機中",
  "There is no ready-made download for this system. Install {tools} yourself, then check again in {settings}.":
    "このシステム向けのビルド済みダウンロードはありません。{tools} をご自身でインストールしてから、{settings} で再確認してください。",
  "Also get Deno (needed for YouTube)": "Deno も入手する（YouTube に必要）",
  "Download tools": "ツールをダウンロード",

  // Formatting
  Best: "最高画質",
  "Audio only": "音声のみ",
  "HLS stream": "HLS ストリーム",
  "DASH stream": "DASH ストリーム",
  "Smooth stream": "Smooth ストリーム",
  "Video file": "動画ファイル",
  "Audio file": "音声ファイル",
  Audio: "音声",
  "+ best audio": "+ 最高音質の音声",
  never: "なし",
  "just now": "たった今",
  "{n} min ago": "{n} 分前",
  "{n} h ago": "{n} 時間前",
  "{n} d ago": "{n} 日前",
  "{name} (original)": "{name}（オリジナル）",

  // Store notifications
  "Downloaded: {title}": "ダウンロード完了: {title}",
  "Failed: {title}": "失敗: {title}",
  "You copied a video link: {url}": "動画のリンクがコピーされました: {url}",
  "Download it": "ダウンロード",
  "{name} was updated": "{name} を更新しました",
  "{name} was updated to {version}": "{name} を {version} に更新しました",
  "Blocked a dangerous site: {host}": "危険なサイトをブロックしました: {host}",
  "Blocked a pop-up to {host}": "{host} へのポップアップをブロックしました",
  "Open it": "開く",
  "Blocked a file download from {host}. Only videos are downloaded.":
    "{host} からのファイルのダウンロードをブロックしました。ダウンロードするのは動画だけです。",
  "Settings saved": "設定を保存しました",
  "Installed {name}": "{name} をインストールしました",
  "Installed {name} {version}": "{name} {version} をインストールしました",
  "Bookmark removed": "ブックマークを削除しました",
  Bookmarked: "ブックマークしました",
};
