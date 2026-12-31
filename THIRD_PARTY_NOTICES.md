# 第三者コンポーネント

ローカル検証用。配布版のライセンス監査は未完了です。上流のチェックアウトはそのまま保ち、native/airplay/build.ps1 と native/usb/CMakeLists.txt がビルド用コピーを変更します。受信プログラムは ZIP に含めません。

| 由来と固定版 | ライセンスの確認範囲 | 用途 |
|---|---|---|
| [GPUI](https://github.com/zed-industries/gpui) gpui / gpui_platform 0.3.0 | Apache-2.0（各 Cargo.toml） | アプリにリンク。Windows では gpui_platform_windows と gpui_renderer_d3d11 も 0.3.0 |
| [image](https://github.com/image-rs/image) 0.25.10 | MIT OR Apache-2.0 | アプリのフレーム保持と回転 |
| [serde](https://github.com/serde-rs/serde) 1.0.230、[serde_json](https://github.com/serde-rs/json) 1.0.157 | MIT OR Apache-2.0 | ローカル設定 |
| [windows-sys](https://github.com/microsoft/windows-rs) 0.61.2 | MIT OR Apache-2.0 | 電源通知、ウィンドウ、ジョブ、計測 |
| [raw-window-handle](https://github.com/rust-windowing/raw-window-handle) 0.6.2 | MIT OR Apache-2.0 OR Zlib | ウィンドウハンドルの取得 |
| [embed-resource](https://github.com/nabijaczleweli/rust-embed-resource) 3.0.12 | MIT | アプリのビルド時に Windows の製品名とバージョンを埋め込む |
| [cc](https://github.com/rust-lang/cc-rs) 1.14.0 | MIT OR Apache-2.0 | USB と AirPlay の Rust 検証ツールで使用 |
| [UxPlay](https://github.com/FDH2/UxPlay/tree/026f9ba0a59d41002958e32f594c50d4be12c687) 026f9ba0a59d41002958e32f594c50d4be12c687 | uxplay.cpp は GPL-3.0-or-later。lib 内に LGPL、GPL、MIT の部品あり | 単体ビルド、コールバックの型検査、復号試験、PIN と承認、名前の UTF-8 転送、広告先の限定、音量制御、appsink、匿名パイプを組み込んだ別プロセス |
| [GStreamer](https://gstreamer.freedesktop.org/) 1.28.10、base / good / bad / libav | MSYS2 のパッケージ表示は LGPL-2.1-or-later | UxPlay と合成データの試験。個々のプラグインと依存 DLL は要監査 |
| [FFmpeg](https://ffmpeg.org/) 9.1-4 | MSYS2 版は GPL-3.0-or-later 表示 | gst-libav 経由 |
| [OpenH264](https://github.com/cisco/openh264) 2.7.0-1、[FDK AAC](https://github.com/mstorsjo/fdk-aac) 3.0.0-1 | BSD-2-Clause、FDK は独自条件 | 合成データの圧縮。配布権、特許等は未確認 |
| [OpenSSL](https://github.com/openssl/openssl) 4.1.1-3、[libplist](https://github.com/libimobiledevice/libplist) 2.9.1-1 | Apache-2.0、libplist パッケージは GPL-2.0-or-later AND LGPL-2.1-or-later 表示 | UxPlay の依存 DLL |
| [Mirract](https://github.com/RayrenSX/iPhoneMirror/tree/502a165041a86699117129d0f2e15abf1a5dd808) 502a165041a86699117129d0f2e15abf1a5dd808 | オリジナルコードは GPL-3.0-only | パケット検証と USB 子プロセスへの Core 静的リンク。実行ファイルは配布しない |
| [libusb](https://github.com/libusb/libusb) 1.0.29 | Mirract 固定版の THIRD_PARTY_NOTICES.md に LGPL-2.1-or-later の記載 | Core のビルド時に import library を使用。DLL は遅延ロード指定で、開発版の直接キャプチャは libusb0 に限定。DLL は同梱しない |
| [libusb-win32](https://github.com/mcuee/libusb-win32) 1.2.6.0 | [Mirract の通知](https://github.com/RayrenSX/iPhoneMirror/blob/502a165041a86699117129d0f2e15abf1a5dd808/THIRD_PARTY_NOTICES.md) では import library が LGPLv3。ドライバーは別途 GPL/LGPL 等の確認が必要 | USB 子プロセスで import library を利用し DLL を遅延ロード。ドライバー、DLL、Apple 製品は同梱しない |

Bonjour は端末に導入済みの `dnssd.dll` を Windows のシステムディレクトリから動的に読み込みます。Apple Devices と同様にバージョンは検証環境に依存し、配布条件の確認は保留です。これらの DLL、サービス、ドライバーをアプリがインストールしたり ZIP に同梱したりすることはありません。

## 開発用 ZIP の依存一覧

`tools/package.ps1` は Windows x64 を対象とした Cargo の依存一覧を `dependencies.csv` に書き出し、収集した原文を `licenses/<名前>-<版>/` に格納します。ビルド時の依存を含むため、実行ファイルにリンクされた部品だけの一覧ではありません。

- `crate` は配布されたクレート直下から収集した通知です。
- `upstream` はクレート内の `.cargo_vcs_info.json` が示す上流コミットの通知です。AccessKit、lyon、profiling、svg_fmt、taffy の計9件について、ソースツリーの `tools/notices/sources.csv` に版、コミット、ファイルの Git オブジェクト ID と取得元を記録しています。ZIP 内の対応表は `notice-sources.csv` です。
- `supplement` は固定版の公開後に追加された通知です。`seahash` 4.1.0（`94b632aeac099031c373599313d5b5f0acbbaec0`）の Cargo.toml は MIT と記載していますが、配布クレートに通知本文はありません。[上流の変更 !8](https://gitlab.redox-os.org/redox-os/seahash/-/merge_requests/8) が出典とする [Rust の LICENSE-MIT](https://github.com/rust-lang/rust/blob/cc66ad468955717ab92600c770da8c1601a4ff33/LICENSE-MIT) を取得しました。[ミラーで固定版と追加後のコミットを比較](https://github.com/redox-unofficial-mirrors/seahash/compare/94b632aeac099031c373599313d5b5f0acbbaec0...74c02182146d1edd7c91a9e6eddefc7390682a70)し、差分が `LICENSE` の追加だけで、本文の Git オブジェクト ID が同じ `31aa79387f27e730e33d871925e152e35e428031` であることを確認しました。クレート本体の版は変更していません。

`tools/package-inputs.ps1` は各依存の通知を集めます。通知本文がない依存がある場合は ZIP の作成を中止します。`tools/test-package.ps1` は収録した原文をファイルごとにビルド元と照合します。

Rust の推移依存とチェックサムはルート、tools/usb-probe、tools/airplay/probe の Cargo.lock に記録しています。[MSYS2](https://repo.msys2.org/mingw/ucrt64/) から取得した [UCRT64 の検証環境](tools/airplay/ucrt64-packages.txt) は開発用です。配布前に対象バイナリごとの依存・ライセンス全文・著作権表示を照合し、GPL 対象には改変分も含む対応ソースとビルド方法を用意します。
