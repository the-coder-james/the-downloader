// Messages from the Rust side (errors, yt-dlp advice from errors.rs, job
// stages, tool descriptions) arrive in English. In Japanese they are looked up
// here, paragraph by paragraph; anything not listed is shown as it came.
// When a Rust message changes, update it here too (a test checks the common
// ones: scripts/i18n.test.mjs).
import { lang } from "./index";

const EXACT: Record<string, string> = {
  // appupdate.rs: checking for a newer version of the app
  "Could not reach GitHub to check for a new version.": "新しいバージョンを確認するために GitHub に接続できませんでした。",
  "GitHub's answer could not be read.": "GitHub からの応答を読み取れませんでした。",
  "GitHub didn't answer the check. Try again later.": "GitHub が確認に応答しませんでした。しばらくしてからもう一度お試しください。",
  "No new version is known.": "新しいバージョンは見つかっていません。",

  // errors.rs: advice for yt-dlp's errors
  "This site needs a JavaScript runtime (Deno). Install it from Settings → Tools.":
    "このサイトには JavaScript ランタイム（Deno）が必要です。設定 → ツール からインストールしてください。",
  "ffmpeg is missing, so video and audio can't be joined. Install it from Settings → Tools.":
    "ffmpeg がないため、映像と音声を結合できません。設定 → ツール からインストールしてください。",
  'This video needs you to be signed in. Sign in on the site in the built-in browser, make sure Settings → "Sign-ins for downloads" uses the built-in browser, then try again.':
    "この動画を見るにはサインインが必要です。内蔵ブラウザでサイトにサインインし、設定 →「ダウンロードに使うサインイン」が内蔵ブラウザになっていることを確認してから、もう一度お試しください。",
  "This video is not available in your country.": "この動画はお住まいの国では視聴できません。",
  "This video is DRM-protected. The Downloader does not remove DRM, so it can't be saved.":
    "この動画は DRM で保護されています。The Downloader は DRM を解除しないため、保存できません。",
  "The site refused the download (403). The link may have expired or may need a sign-in: open the page again, play the video, and retry.":
    "サイトがダウンロードを拒否しました（403）。リンクの期限が切れたか、サインインが必要な可能性があります。ページを開き直して動画を再生し、もう一度お試しください。",
  "Not found (404). The link has expired or the video was removed.":
    "見つかりません（404）。リンクの期限が切れたか、動画が削除されています。",
  "The site is limiting requests (429). Wait a few minutes and try again.":
    "サイトがリクエストを制限しています（429）。数分待ってからもう一度お試しください。",
  'yt-dlp doesn\'t recognise this address. Open it in the built-in browser, play the video and click "Download this video" on it.':
    "yt-dlp はこのアドレスに対応していません。内蔵ブラウザで開いて動画を再生し、動画上の「この動画をダウンロード」をクリックしてください。",
  'That quality isn\'t available for this video. Pick another quality or "Best".':
    "この動画ではその画質を選べません。別の画質か「最高画質」を選んでください。",
  "This video is no longer available.": "この動画はもう視聴できません。",
  "This live stream hasn't started yet.": "このライブ配信はまだ始まっていません。",
  "The disk is full. Free some space or choose another download folder.":
    "ディスクがいっぱいです。空き容量を増やすか、別の保存先フォルダを選んでください。",
  "The app can't write to the download folder. Choose another folder in Settings.":
    "保存先フォルダに書き込めません。設定で別のフォルダを選んでください。",
  "yt-dlp couldn't read this site. The site has probably changed: update yt-dlp in Settings → Tools and try again.":
    "yt-dlp がこのサイトを読み取れませんでした。サイトが変更された可能性があります。設定 → ツール で yt-dlp を更新してから、もう一度お試しください。",
  "Network problem. Check your connection and try again.": "ネットワークの問題です。接続を確認してから、もう一度お試しください。",

  // Job stages
  "Checking the stream": "ストリームを確認中",
  "Receiving the file from the page": "ページからファイルを受信中",
  "Recording from the player": "プレーヤーから録画中",
  Recording: "録画中",
  "Saving the recording": "録画を保存中",
  "Joining video and audio": "映像と音声を結合中",
  "Converting audio": "音声を変換中",
  "Fixing the file": "ファイルを修正中",
  "Converting video": "動画を変換中",
  "Converting subtitles": "字幕を変換中",
  "Adding subtitles": "字幕を追加中",
  "Adding details": "情報を追加中",
  Saving: "保存中",
  Processing: "処理中",
  "Stopped when the app closed. Retry to start it again.": "アプリの終了時に停止しました。再試行すると再開します。",
  "The download stopped because of an error in the app. Retry to start it again.":
    "アプリ内のエラーでダウンロードが止まりました。再試行すると再開します。",
  "Video from the page": "ページの動画",

  // Tool descriptions (tools.rs)
  "Finds and downloads the video": "動画を探してダウンロードします",
  "Joins video and audio, converts formats": "映像と音声の結合と形式の変換をします",
  "JavaScript runtime yt-dlp needs for YouTube": "yt-dlp が YouTube で必要とする JavaScript ランタイム",
  "Optional second engine for HLS and DASH streams yt-dlp can't read":
    "yt-dlp が読み取れない HLS・DASH ストリーム用の、追加のエンジン（任意）",

  // Scriptlets status (blocker.rs)
  off: "オフ",
  "setting up": "準備中",

  // Errors from commands
  "An update is already running": "すでに更新を実行中です",
  "Cancel the download first": "先にダウンロードをキャンセルしてください",
  "Could not save the recording.": "録画を保存できませんでした。",
  "No such tab": "そのタブはありません",
  "The tab was closed": "タブは閉じられました",
  "The Downloader is running from a temporary place. Move it into your Applications folder (or a folder of your own), open it from there, then connect again.":
    "The Downloader が一時的な場所から実行されています。「アプリケーション」フォルダ（または自分のフォルダ）に移動し、そこから開いてから、もう一度接続してください。",
  "The Downloader is running from a disk image. Drag it into your Applications folder, open it from there, then connect again.":
    "The Downloader がディスクイメージから実行されています。「アプリケーション」フォルダにドラッグし、そこから開いてから、もう一度接続してください。",
  "Nothing was recorded. Play the video while the recording runs.": "何も録画されませんでした。録画中は動画を再生してください。",
  "Nothing was recorded.": "何も録画されませんでした。",
  "Only recordings can be stopped and kept": "停止して保存できるのは録画だけです",
  "That doesn't look like a Google API key.": "Google の API キーではないようです。",
  "The DNS provider could not answer for this site": "DNS プロバイダがこのサイトについて応答できませんでした",
  "The converted scriptlets look incomplete": "変換したスクリプトレットが不完全なようです",
  "The end of the part to keep must come after its start": "残す部分の終わりは始まりより後にしてください",
  "The part to keep must be within the video": "残す部分は動画の範囲内にしてください",
  "The start time has passed. Choose a later time, or start it now.": "開始時刻を過ぎています。もっと後の時刻を選ぶか、今すぐ開始してください。",
  "Downloads can be scheduled at most 30 days ahead.": "ダウンロードを予約できるのは 30 日先までです。",
  "The part kept came out empty. This site may not let part of a file be downloaded on its own: download the whole video instead.":
    "残した部分が空になりました。このサイトではファイルの一部だけをダウンロードできない可能性があります。動画全体をダウンロードしてください。",
  "The yt-dlp release is not signed with yt-dlp's key, so it was not installed": "yt-dlp のリリースに yt-dlp の鍵による署名がないため、インストールしませんでした",
  "yt-dlp's signing key in the app is not the expected one": "アプリ内の yt-dlp の署名鍵が想定と異なります",
  "The file is no longer there. It may have been moved or deleted.": "ファイルが見つかりません。移動または削除された可能性があります。",
  "The release file is not on the project's own download page": "リリースファイルがプロジェクト公式のダウンロードページにありません",
  "The stream address returned something too large to be a playlist.": "ストリームのアドレスから返されたデータが大きすぎ、プレイリストではないようです。",
  "This download is still running": "このダウンロードはまだ実行中です",
  "This playlist has no videos that can be downloaded.": "このプレイリストにはダウンロードできる動画がありません。",
  "This site's name does not exist": "このサイト名は存在しません",
  "This video came from the page itself. Open the page again and pick the video to save it.":
    "この動画はページ自体から取得したものです。ページを開き直し、動画を選んで保存してください。",
  "This video is DRM-protected. The Downloader does not remove DRM, so it cannot be saved.":
    "この動画は DRM で保護されています。The Downloader は DRM を解除しないため、保存できません。",
  "Too many redirects": "リダイレクトが多すぎます",
  "Type an address or a search": "アドレスか検索語を入力してください",
  "Converting the scriptlets took too long": "スクリプトレットの変換に時間がかかりすぎました",
  "DNS-over-HTTPS is off": "DNS-over-HTTPS はオフです",
  "Enter a web address that starts with http:// or https://": "http:// または https:// で始まるアドレスを入力してください",
  "No Safe Browsing API key is saved": "セーフ ブラウジングの API キーが保存されていません",
  "No app data folder": "アプリのデータフォルダがありません",
  "No log folder": "ログフォルダがありません",
  "No such download": "そのダウンロードはありません",
  "Only http:// and https:// addresses can be downloaded": "ダウンロードできるのは http:// と https:// のアドレスだけです",
  "Only web pages can be bookmarked": "ブックマークできるのはウェブページだけです",
  "Scriptlets need Deno to be set up once. Install it in Settings → Tools.":
    "スクリプトレットの準備には一度だけ Deno が必要です。設定 → ツール でインストールしてください。",
  "The extension folder is missing from this installation": "このインストールには拡張機能のフォルダがありません",
  "The page was closed. Open it again and pick the video.": "ページが閉じられました。開き直して動画を選んでください。",
  "The recording had not started yet, so there is nothing to keep.": "録画がまだ始まっていなかったため、保存するものはありません。",
  "The release file has no published checksum, so it was not installed": "リリースファイルに公開チェックサムがないため、インストールしませんでした",
  "The release lists no files": "リリースにファイルがありません",
  "This download has no file": "このダウンロードにはファイルがありません",
  "This page can't be opened outside the app": "このページはアプリの外では開けません",
  "This site's name can't be looked up": "このサイト名を調べられません",
  "This video can't be recorded": "この動画は録画できません",
  "This video can't be saved from the page": "この動画はページから保存できません",
  "Could not save the crash report": "クラッシュレポートを保存できませんでした",
  "No page is open": "ページが開かれていません",
  "The published checksum file is not valid": "公開されているチェックサムファイルが正しくありません",
  "N_m3u8DL-RE could not download this stream.": "N_m3u8DL-RE はこのストリームをダウンロードできませんでした。",
  "Part of this stream could not be checked for DRM, so it was not downloaded.":
    "このストリームの一部で DRM の有無を確認できなかったため、ダウンロードしませんでした。",
  "The recorded tracks could not be joined into one file.": "録画したトラックを 1 つのファイルにまとめられませんでした。",
  "This site has no address": "このサイトにはアドレスがありません",
  "The DNS answer could not be read": "DNS の応答を読み取れませんでした",
};

/** Messages with a part that varies: [pattern, Japanese with $1, $2…]. */
const PATTERNS: [RegExp, string][] = [
  [/^yt-dlp said: ([\s\S]*)$/, "yt-dlp のメッセージ: $1"],
  [/^ready \((\d+) scriptlets\)$/, "準備完了（スクリプトレット $1 個）"],
  [/^error: ([\s\S]*)$/, "エラー: $1"],
  [/^At most (\d+) downloads can be added at once\.$/, "一度に追加できるダウンロードは $1 件までです。"],
  [/^You can have up to (\d+) tabs open\. Close one first\.$/, "開けるタブは $1 個までです。先にどれかを閉じてください。"],
  [/^You can keep up to (\d+) bookmarks\. Remove some first\.$/, "ブックマークは $1 件まで保存できます。先にいくつか削除してください。"],
  [/^The download folder does not exist: (.*)\. Choose another one in Settings\.$/, "保存先フォルダがありません: $1。設定で別のフォルダを選んでください。"],
  [/^The download folder does not exist: (.*)$/, "保存先フォルダがありません: $1"],
  [/^(\S+) is already being installed$/, "$1 はすでにインストール中です"],
  [/^(\S+) is being installed$/, "$1 をインストール中です"],
  [/^Could not open a tab: ([\s\S]*)$/, "タブを開けませんでした: $1"],
  [/^Could not remove the key: ([\s\S]*)$/, "キーを削除できませんでした: $1"],
  [/^Safe Browsing refused the request: ([\s\S]*)$/, "セーフ ブラウジングがリクエストを拒否しました: $1"],
  [/^Safe Browsing could not be reached: ([\s\S]*)$/, "セーフ ブラウジングに接続できませんでした: $1"],
  [/^Unexpected Safe Browsing answer: ([\s\S]*)$/, "セーフ ブラウジングから予期しない応答がありました: $1"],
  [/^Could not save the key in the system's credential store: ([\s\S]*)$/, "システムの資格情報ストアにキーを保存できませんでした: $1"],
  [/^The system's credential store is not available: ([\s\S]*)$/, "システムの資格情報ストアを利用できません: $1"],
  [/^The DNS-over-HTTPS provider could not be reached: ([\s\S]*)$/, "DNS-over-HTTPS プロバイダに接続できませんでした: $1"],
  [/^Could not start yt-dlp: ([\s\S]*)$/, "yt-dlp を起動できませんでした: $1"],
  [/^Could not start N_m3u8DL-RE: ([\s\S]*)$/, "N_m3u8DL-RE を起動できませんでした: $1"],
  [/^Could not run ffmpeg: ([\s\S]*)$/, "ffmpeg を実行できませんでした: $1"],
  [/^Could not run Deno: ([\s\S]*)$/, "Deno を実行できませんでした: $1"],
  [/^Could not reach the page: ([\s\S]*)$/, "ページに接続できませんでした: $1"],
  [/^Could not read the stream address: ([\s\S]*)$/, "ストリームのアドレスを読み取れませんでした: $1"],
  [/^Could not save the file: ([\s\S]*)$/, "ファイルを保存できませんでした: $1"],
  [/^Could not save the recording: ([\s\S]*)$/, "録画を保存できませんでした: $1"],
  [/^Could not write the recording: ([\s\S]*)$/, "録画を書き込めませんでした: $1"],
  [/^Could not download the scriptlets: ([\s\S]*)$/, "スクリプトレットをダウンロードできませんでした: $1"],
  [/^Converting the scriptlets failed: ([\s\S]*)$/, "スクリプトレットの変換に失敗しました: $1"],
  [/^(\S+) did not match its pinned checksum, so scriptlets were not set up\.$/, "$1 が固定のチェックサムと一致しなかったため、スクリプトレットを準備しませんでした。"],
  [/^The page could not read the video: ([\s\S]*)$/, "ページが動画を読み取れませんでした: $1"],
  [/^Download failed from (\S+): ([\s\S]*)$/, "$1 からのダウンロードに失敗しました: $2"],
  [/^Download interrupted: ([\s\S]*)$/, "ダウンロードが中断されました: $1"],
  [/^Could not replace (\S+) \(is a download running\?\): ([\s\S]*)$/, "$1 を置き換えられませんでした（ダウンロードを実行中ですか？）: $2"],
  [/^No published checksum for (\S+)$/, "$1 の公開チェックサムがありません"],
  [/^The latest N_m3u8DL-RE release has no (\S+) build$/, "N_m3u8DL-RE の最新リリースには $1 向けのビルドがありません"],
  [/^N_m3u8DL-RE crashed: ([\s\S]*)$/, "N_m3u8DL-RE がクラッシュしました: $1"],
  [
    /^This yt-dlp \((\S+)\) is too old: versions before (\S+) have a known security problem\. Update it in Settings → Tools\.$/,
    "この yt-dlp（$1）は古すぎます。$2 より前のバージョンには既知のセキュリティ上の問題があります。設定 → ツール で更新してください。",
  ],
];

function one(part: string): string {
  // Own entries only: a message such as "constructor" must not find Object's.
  const exact = Object.prototype.hasOwnProperty.call(EXACT, part) ? EXACT[part] : undefined;
  if (exact) return exact;
  for (const [re, ja] of PATTERNS) {
    const m = part.match(re);
    if (m) return ja.replace(/\$(\d)/g, (_, i: string) => one(m[Number(i)] ?? ""));
  }
  return part;
}

/** A message from the Rust side, in the interface language. */
export function tr(text: string): string;
export function tr(text: string | null | undefined): string | null;
export function tr(text: string | null | undefined): string | null {
  if (text == null || lang() !== "ja") return text ?? null;
  return text.split("\n\n").map(one).join("\n\n");
}

/** For the test script: every exact message and pattern. */
export const _messages = { EXACT, PATTERNS };
