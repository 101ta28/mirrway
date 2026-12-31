# mirrway

Windows 11 x64 向けの画面ミラーリングアプリ。[Phase 3 までの開発版](docs/implementation-status.md) です。実機の対応確認と配布審査は未完了です。ZIP 単体では合成映像を試せます。AirPlay と USB の実験には次の手順で別途ビルドした受信プログラムが必要です。

## 起動と停止

ZIP を使う場合は展開後に `mirrway.exe` を開きます。ソースから起動する場合は Rust の x86_64-pc-windows-msvc ツールチェーン、Visual Studio の C++ デスクトップ開発環境、Windows SDK、D3D11 が使えるデスクトップを用意し、リポジトリのルートで実行します。

```powershell
cargo run --locked
```

1. 操作画面で「接続要求を送る」を押します。要求はアプリ内で生成し、ネットワークや USB を使いません。
2. 30 秒以内に「許可」を押すと、別ウィンドウの mirrway Preview にカラーバーと動く白い正方形が表示されます。要求と許可にはそれぞれ Enter も使えます。「拒否」または期限切れでは映像を表示しません。
3. 操作画面で R を押すと 16:9、9:16、4:3 の順に切り替わります。プレビューをリサイズしても白い正方形が伸びないことを確認します。
4. 操作画面で Esc を押すと拒否または停止し、プレビューは待機表示に戻ります。どちらかのウィンドウを閉じると両方終了します。

映像が出ないときは操作画面の状態と承認期限を確認してください。起動できない場合は PowerShell のエラー、MSVC と Windows SDK の有無、D3D11 が使える対話セッションかを確認してください。

## 端末から接続する

[受信プログラムのビルド](#受信プログラムのビルド)と[検証環境の確認](docs/acceptance.md)を済ませてから、`target/release/mirrway.exe` を起動します。初期設定では受信はオフです。方式を選んで **E** で有効にしても、**Enter** を押すまでは待機や検索を始めません。

- **AirPlay（1）**　受信機名を変える場合は N で編集し、Enter で保存します。許可済みの検証 LAN で「受信開始」を押し、端末の「画面ミラーリング」でその名前を選びます。パスワードを求められたら、PC の操作画面に大きく表示された4桁の PIN を30秒以内に入力します。
- **USB（2）**　管理者が信頼設定、署名済みフィルター、HVCI 互換性と復旧手順を確認した検証 PC が必要です。「USB を検索」を押し、クリックまたは Tab と Shift+Tab で対象を選びます。信頼やロック状態を変更したら F5 で再検索します。「接続」が表示されたら対象を確認して Enter を押します。
- **停止と再接続**　操作画面の Esc で停止します。「停止中」が消えるのを待って再度開始してください。USB 復旧を確認できなかった場合は、再接続の前に Apple Devices で端末の認識を確認します。

受信先が見つからない場合や音が出ない場合は[トラブルシュートと OBS の設定](docs/acceptance.md)を参照してください。操作画面で D を押すと、端末名や PIN を含まない診断を `%LOCALAPPDATA%\mirrway\diagnostics.txt` に保存できます。

## 自動テスト

```powershell
cargo fmt --all --check
cargo clippy --locked --all-targets -- -D warnings
cargo test --locked
cargo run --locked -- --smoke
```

`--smoke` にはデスクトップが必要です。日本語の変換と確定、表示言語の切り替え、接続の拒否・再要求・承認を検査します。合成映像を 1280×720、720×1280、1024×768 に切り替え、停止後に映像が消えることも確認します。模擬 PIN の表示中はプレビューの全画面と最前面が解除され、拒否後には元に戻ることを確認します。ショートカットは GPUI にキー入力を送って検査し、変換中と確定時の文字は入力ハンドラーに渡します。物理キーボードや実際の IME の候補選択は検査に含みません。

## 受信プログラムのビルド

本体と受信プログラムは同じソースツリーからビルドしてください。以前の開発版から更新する場合も、使う方式の受信プログラムを再ビルドします。旧版で端末の種類を確認できない場合、USB 接続は選べません。

[AirPlay の準備手順](docs/airplay-build.md)で UxPlay と MSYS2 UCRT64 を用意します。USB を使う場合は[USB の検証手順](#usb-パケット解析のみを試す)で Mirract の固定版も取得します。両方式のビルドには Visual Studio の MSVC x64 と Windows SDK を備えた開発環境を使います。USB のビルドには CMake 3.25 以上と Ninja も必要です。

```powershell
powershell.exe -NoProfile -File native/airplay/build.ps1
native/usb/build.cmd
cargo test --locked -- --include-ignored
cargo build --release --locked
target/release/mirrway.exe --stress
target/release/mirrway.exe --media-smoke
powershell.exe -NoProfile -File tools/measure-idle.ps1
```

`--include-ignored` で受信機名の UTF-8 転送、認証前の音声エラー、USB の出力障害と復旧の通知、USB 選択直後のキャンセル、両方式での受信プロセスの異常終了と復旧を追加検査します。`--stress` と `--media-smoke` は両方の受信プログラムを合成入力で動かします。`--media-smoke` は720pの合成映像を表示し、縦横の切り替えや手動回転の前後で映像が更新されるかを確認します。各条件で約3秒間の受信・描画 FPS とスキップ数、接続開始からの最長受信間隔・描画更新間隔を出力します。この試験と待機負荷測定にはデスクトップが必要です。AirPlay だけを試すときは USB のビルドと両方の受信プログラムが必要な3つの試験を省略できます。方式ごとの[合成映像による連続試験](docs/acceptance.md#合成映像による連続試験)と、実機向けの[負荷測定](docs/acceptance.md#受信中の負荷測定)・[映像遅延と音ずれの測定](docs/acceptance.md#映像遅延と音ずれの測定)も用意しています。

## 開発用 ZIP を作成して確認する

```powershell
powershell.exe -NoProfile -File tools/package.ps1
powershell.exe -NoProfile -File tools/test-package.ps1 -CheckRejections
```

`target/package` に未署名の開発用 ZIP と `.sha256` ができます。検査では ZIP のハッシュ、本体 EXE の一致と製品情報、同梱文書、Cargo の依存一覧と通知ファイルの本文をビルド元と照合します。`-CheckRejections` を付けると、メモリ上で通知の欠落や書き換え、依存一覧の変更、想定外の DLL を含む ZIP が拒否されることも検査します。版を変更する場合は `crates/app/Cargo.toml` と3つの実行ファイルで共用する `native/mirrway.rc` を更新してください。

ハッシュの照合には対象 ZIP と一緒に生成した `.sha256` を使います。PowerShell の実行環境によって圧縮結果が変わる場合があります。ZIP 内の README のビルド手順はソースツリー向けです。受信プログラムやドライバーは含まれません。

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
