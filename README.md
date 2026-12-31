# mirrway

Windows 11 x64 向けの画面ミラーリングアプリ。[Phase 3 までの開発版](docs/implementation-status.md) です。実機の対応確認と配布審査は未完了です。ZIP 単体では合成映像を試せます。AirPlay と USB の実験には次の手順で別途ビルドした受信プログラムが必要です。

## 起動と停止

Rust の x86_64-pc-windows-msvc ツールチェーン、Visual Studio の C++ デスクトップ開発環境、Windows SDK、D3D11 が使えるデスクトップを用意します。リポジトリのルートで実行します。

```powershell
cargo run --locked
```

1. 操作画面で「接続要求を送る」を押します。要求はアプリ内で生成し、ネットワークや USB を使いません。
2. 30 秒以内に「許可」を押すと、別ウィンドウの mirrway Preview にカラーバーと動く白い正方形が表示されます。要求と許可にはそれぞれ Enter も使えます。「拒否」または期限切れでは映像を表示しません。
3. 操作画面で R を押すと 16:9、9:16、4:3 の順に切り替わります。プレビューをリサイズしても白い正方形が伸びないことを確認します。
4. 操作画面で Esc を押すと拒否または停止し、プレビューは待機表示に戻ります。どちらかのウィンドウを閉じると両方終了します。

映像が出ないときは操作画面の状態と承認期限を確認してください。起動できない場合は PowerShell のエラー、MSVC と Windows SDK の有無、D3D11 が使える対話セッションかを確認してください。

## 自動テスト

```powershell
cargo fmt --all --check
cargo clippy --locked --all-targets -- -D warnings
cargo test --locked
cargo run --locked -- --smoke
```

最後のコマンドにはデスクトップが必要です。操作画面の処理を直接呼び、プレビューの描画処理が選んだ形式を確認して終了します。出力が順に None、1280×720、720×1280、1024×768、None となることを確認します。画素や物理キーボードの検査は含みません。

## 受信プログラムのビルド

下記の両方の手順で固定版の上流ソースと MSYS2 UCRT64（CMake、Ninja、GStreamer とプラグイン）を準備します。Visual Studio の MSVC x64 と Windows SDK も使います。AirPlay だけを試す場合は USB 関連の手順を省略できます。

```powershell
powershell.exe -NoProfile -File native/airplay/build.ps1
native/usb/build.cmd
cargo build --release --locked
target/release/mirrway.exe --stress
target/release/mirrway.exe --media-smoke
powershell.exe -NoProfile -File tools/measure-idle.ps1
```

`--stress` と `--media-smoke` は両方の受信プログラムを合成入力で動かします。後者と待機負荷測定にはデスクトップが必要です。実機用の起動には `target/release/mirrway.exe` を使います。受信開始前に[接続条件、停止方法、OBS と削除の手順](docs/acceptance.md)を確認してください。USB の事前条件には Apple Devices、署名済みの適合フィルターと libusb0.dll が含まれます。自動導入はありません。

`powershell.exe -NoProfile -File tools/package.ps1` で `target/package` に未署名の開発用 ZIP と SHA-256 を作成します。ZIP 内の README のビルド手順はソースツリー向けです。ZIP に受信プログラムやドライバーは含まれません。

## AirPlay 受信候補をオフラインで検証する

[UxPlay の準備手順](docs/airplay-build.md) に沿って環境を用意した後、次のコマンドを実行します。受信機のビルドと合成データの復号、Rust へのコールバックをそれぞれ検証します。どちらも受信を開始しません。

```powershell
powershell.exe -NoProfile -File tools/airplay/build.ps1 -Media
cargo run --locked --manifest-path tools/airplay/probe/Cargo.toml
```

## USB パケット解析のみを試す

Git と C++20 が必要です。初回のみ以下の Git コマンドで [Mirract](THIRD_PARTY_NOTICES.md) のソースを取得します。既に同じ版がある場合は Cargo の行だけを実行します。

```powershell
git clone --revision=502a165041a86699117129d0f2e15abf1a5dd808 --depth 1 https://github.com/RayrenSX/iPhoneMirror.git target/Mirract
cargo run --locked --manifest-path tools/usb-probe/Cargo.toml
```

Git が `--revision` を認識しない場合は新しい作業先に通常の clone を行い、指定コミットを checkout してください。版やソースに差分がある場合はその作業を残し、別の新しい作業先で試してください。成功時は `PASS` と表示します。ドライバーや端末は不要です。`target` 以下は Cargo のクリーン時に消えるため、上流での開発には使わないでください。

[実機での受信・停止と復旧](docs/test-plan.md) · [互換表](docs/compatibility.md) · [構成](docs/architecture.md) · [採用判断](docs/adr/0001-transport-backends.md)
