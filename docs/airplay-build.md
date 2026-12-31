# UxPlay 1.74 の Windows x64 検証

リポジトリのルートから PowerShell で実行します。ビルドと合成データの試験では受信機を広告しません。実機との接続は[別の試験](test-plan.md)です。

## 準備済みの環境で実行する

```powershell
powershell.exe -NoProfile -File tools/airplay/build.ps1 -Media
cargo run --locked --manifest-path tools/airplay/probe/Cargo.toml
```

1. 最初のコマンドは UxPlay のコミットと作業ツリーを確認し、内蔵 mDNS を使って Release ビルドします。`-rc` に空の設定ファイルを指定し、`-v` と `-h` で版と起動オプションを検査します。出力先は `target/uxplay-build` です。`uxplay.exe` の実行には UCRT64 の DLL が必要です。ハッシュは `uxplay.sha256`、パッケージ一覧は `packages.txt` に残ります。
2. `-Media` を付けると、UxPlay の静的ライブラリにリンクした `media-check.exe` が上流の `gstreamer_init` と合成映像・音声の試験を実行します。各形式で復号したバッファの長さ、信号の有無、出力数、ストリームの正常終了を確認します。出力先はメモリ上の appsink です。ディスプレイやスピーカーへの出力、画質や同期精度は対象外です。
3. Cargo のコマンドは MSVC と上流ヘッダーのみを使用します。C++ から Rust へのコールバック試験が通ると `PASS` を表示します。上の復号試験とは独立しています。

## 新しい作業先に準備する場合

開発用 PC に導入の許可がある場合だけ行います。Git の checkout とビルドには同じ Windows ユーザーを使用してください。既存の checkout や MSYS2 環境は上書きしません。`cargo clean` は `target` 内のソースとツールも削除するため注意してください。

```powershell
git clone --revision=026f9ba0a59d41002958e32f594c50d4be12c687 --depth 1 https://github.com/FDH2/UxPlay.git target/UxPlay
```

`detected dubious ownership` が出た場合は、取得したユーザーとビルドするユーザーが異なります。Git の安全設定は変更せず、取得したユーザーで実行するか、自分が所有する別の作業先で取得からやり直してください。

コールバック試験とソースの準備だけならここまでで十分です。`powershell.exe -NoProfile -File native/airplay/build.ps1 -PrepareOnly` で、固定コミットから `target/receiver-src` にソースを展開し、アプリ用の変更を適用できます。CI はここまでを検査します。受信プログラムのコンパイルと合成映像の試験には以下の環境が必要です。

受信機のビルドには [MSYS2 公式配布元](https://repo.msys2.org/distrib/x86_64/) のアーカイブを使います。検証時に取得したファイルの SHA-256 と照合し、作業フォルダ内に展開します。次の設定は専用の PowerShell セッションで行い、作業後はそのセッションを終了してください。

```powershell
$archive = 'target/msys2-base-20261216.tar.xz'
curl.exe -fLSs https://repo.msys2.org/distrib/x86_64/msys2-base-x86_64-20261216.tar.xz -o $archive
if ($LASTEXITCODE -or (Get-FileHash $archive).Hash -ne '4FC0648206189B7A97146DCD52AB305E26F64475910D7933F2E905D3D5C2B702') { throw 'Archive mismatch' }
tar.exe -xf $archive -C target
if ($LASTEXITCODE) { throw 'Extraction failed' }
$env:MSYSTEM = 'UCRT64'
$env:CHERE_INVOKING = '1'
$env:HOME = '/home/build'
$env:TEMP = (Resolve-Path target/msys64/tmp).Path
$env:TMP = $env:TEMP
target/msys64/usr/bin/bash.exe -lc 'pacman -Sy --needed mingw-w64-ucrt-x86_64-{gcc,cmake,ninja,pkgconf,openssl,libplist,gstreamer,gst-plugins-base}'
if ($LASTEXITCODE) { throw 'Build dependencies missing' }
target/msys64/usr/bin/bash.exe -lc 'pacman -S --needed mingw-w64-ucrt-x86_64-{gst-plugins-good,gst-plugins-bad,gst-libav,fdk-aac,openh264}'
```

最後の行は実行時と復号試験用です。MSYS2 はパッケージが更新されます。今回使用した [UCRT64 の版一覧](../tools/airplay/ucrt64-packages.txt) と異なる場合は試験時に警告を出します。版の自動固定やダウングレードは行いません。

## 2026-12-31 の測定結果

| 試験 | 入力 | 復号結果 |
|---|---|---|
| H.264 | 320×180、30 fps、OpenH264 で圧縮 | I420 で12フレーム |
| AAC-ELD | 44.1 kHz、480 samples × 16、FDK AAC | ステレオ7,680サンプルフレーム |
| AAC-LC | 44.1 kHz、1,024 samples × 16、FDK AAC | 前後の埋め合わせを含むステレオ18,432サンプルフレーム |
| ALAC | 44.1 kHz、1,024 samples × 16 | ステレオ16,384サンプルフレーム |

音声出力形式は S16LE、数はチャンネル当たりです。初回は `avenc_aac` → `avdec_aac` で有効な出力が得られませんでした。AAC-LC の入力生成を `fdkaacenc` に替え、上流と同じ `codec_data=1210` を確認しました。AAC-ELD は FDK の API で生成し、上流の `f8e85000` を指定して `avdec_aac` に渡しました。実機が送信するデータの互換性は未確認です。
