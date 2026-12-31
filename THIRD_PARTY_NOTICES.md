# 第三者コンポーネント

ローカル検証用。配布版のライセンス監査は未完了です。上流のチェックアウトはそのまま保ち、native/airplay/build.ps1 と native/usb/CMakeLists.txt がビルド用コピーを変更します。受信プログラムは ZIP に含めません。

| 由来と固定版 | ライセンスの確認範囲 | 用途 |
|---|---|---|
| [GPUI](https://github.com/zed-industries/gpui) gpui / gpui_platform 0.3.0 | Apache-2.0（各 Cargo.toml） | アプリにリンク。Windows では gpui_platform_windows と gpui_renderer_d3d11 も 0.3.0 |
| [cc](https://github.com/rust-lang/cc-rs) 1.14.0 | MIT OR Apache-2.0 | USB と AirPlay の Rust 検証ツールのビルド時のみ |
| [UxPlay](https://github.com/FDH2/UxPlay/tree/026f9ba0a59d41002958e32f594c50d4be12c687) 026f9ba0a59d41002958e32f594c50d4be12c687 | uxplay.cpp は GPL-3.0-or-later。lib 内に LGPL、GPL、MIT の部品あり | 単体ビルド、コールバックの型検査、復号試験、PIN 通知と appsink を組み込んだ別プロセス |
| [GStreamer](https://gstreamer.freedesktop.org/) 1.28.10、base / good / bad / libav | MSYS2 のパッケージ表示は LGPL-2.1-or-later | UxPlay と合成データの試験。個々のプラグインと依存 DLL は要監査 |
| [FFmpeg](https://ffmpeg.org/) 9.1-4 | MSYS2 版は GPL-3.0-or-later 表示 | gst-libav 経由 |
| [OpenH264](https://github.com/cisco/openh264) 2.7.0-1、[FDK AAC](https://github.com/mstorsjo/fdk-aac) 3.0.0-1 | BSD-2-Clause、FDK は独自条件 | 合成データの圧縮。配布権、特許等は未確認 |
| [OpenSSL](https://github.com/openssl/openssl) 4.1.1-3、[libplist](https://github.com/libimobiledevice/libplist) 2.9.1-1 | Apache-2.0、libplist パッケージは GPL-2.0-or-later AND LGPL-2.1-or-later 表示 | UxPlay の依存 DLL |
| [Mirract](https://github.com/RayrenSX/iPhoneMirror/tree/502a165041a86699117129d0f2e15abf1a5dd808) 502a165041a86699117129d0f2e15abf1a5dd808 | オリジナルコードは GPL-3.0-only | パケット検証と USB 子プロセスへの Core 静的リンク。実行ファイルは配布しない |
| [libusb-win32](https://github.com/mcuee/libusb-win32) 1.2.6.0 | [Mirract の通知](https://github.com/RayrenSX/iPhoneMirror/blob/502a165041a86699117129d0f2e15abf1a5dd808/THIRD_PARTY_NOTICES.md) では import library が LGPLv3。ドライバーは別途 GPL/LGPL 等の確認が必要 | USB 子プロセスで import library を利用し DLL を遅延ロード。ドライバー、DLL、Apple 製品は同梱しない |

Rust の推移依存とチェックサムはルート、tools/usb-probe、tools/airplay/probe の Cargo.lock に記録しています。[MSYS2](https://repo.msys2.org/mingw/ucrt64/) から取得した [UCRT64 の検証環境](tools/airplay/ucrt64-packages.txt) は開発用です。配布前に対象バイナリごとの依存・ライセンス全文・著作権表示を照合し、GPL 対象には改変分も含む対応ソースとビルド方法を用意します。
