# ADR 0001　受信候補を個別に検証する

2026-12-31　単体検証時の判断です。その後の開発版への組み込みは [ADR 0002](0002-receiver-processes.md) を参照してください。正式版への採用は保留しています。

## AirPlay

[UxPlay の固定版](https://github.com/FDH2/UxPlay/blob/026f9ba0a59d41002958e32f594c50d4be12c687/README.md) を単体試験に使います。Windows 用のビルド手順、GStreamer による映像・音声出力、接続時の認証があります。初回ペアリング用の `-pin` では再接続時に入力が省略されるため、単体試験は引数なしの `-pw` を選びます。上流は Digest 認証の弱さも説明しています。信頼済みの隔離 LAN に限定し、広告先の制限、承認前のメディア遮断、同時要求の拒否を確認するまで製品には組み込みません。

固定版の [CMakeLists.txt](https://github.com/FDH2/UxPlay/blob/026f9ba0a59d41002958e32f594c50d4be12c687/CMakeLists.txt) では Windows の既定は内蔵 mDNS です。上流 README の Windows 手順には Bonjour SDK が登場しますが、今回は `USE_DNS_SD=OFF` で SDK なしのビルドを確認しました。[内蔵実装](https://github.com/FDH2/UxPlay/blob/026f9ba0a59d41002958e32f594c50d4be12c687/lib/mdnsd/mdnsd.c) は IPv4 のグループ参加に失敗すると INADDR_ANY で再試行する場合があります。信頼済みインターフェイスへの限定は保証できないため、隔離された検証環境だけで受信を試します。

## USB

[Mirract の構成](https://github.com/RayrenSX/iPhoneMirror/blob/502a165041a86699117129d0f2e15abf1a5dd808/docs/en/ARCHITECTURE.md) は、信頼確認用の USBMux と QuickTime インターフェイス用の端末別フィルターを分けています。映像を D3D11、PCM を WASAPI に送る経路があるため調査対象にしました。Apple Devices だけでの直接取得は確認できていません。

署名と [HVCI 互換性](https://learn.microsoft.com/en-us/windows-hardware/drivers/bringup/device-guard-and-credential-guard) は別々に確認します。libusb-win32 1.2.6.0 の対象範囲や復元性を確認できなければ導入を見送ります。USB テザリングは Wi-Fi 専用 iPad のオフライン試験を満たしません。フィルターが使えない場合は USB を未対応と記録し、別の署名済み経路を調べます。

## 描画と配布

GPUI 0.3.0 自体が Windows で D3D11 を利用するため、最初は独立した GPUI ウィンドウを使います。gpui-component の追加や専用 Win32 描画実装の判断は、実フレーム転送、DPI 変更、デバイスロストの評価後に行います。

[第三者部品](../../THIRD_PARTY_NOTICES.md) のうち Mirract の解析器は検証ツールだけにリンクします。GPL-3.0-only との整合性、UxPlay 内の個別ライセンス、OpenSSL 4.1.1、GStreamer プラグインとコーデックの配布条件、対応ソースの提供方法を確認するまで本体ライセンスは未確定です。IPC で分離した場合も同じ監査を行います。
