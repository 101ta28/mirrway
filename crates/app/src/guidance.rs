use crate::{
    Controls, Source,
    receiver::{Failure, Readiness},
};

impl Controls {
    pub(super) fn device_status(&self, state: Readiness) -> (&'static str, &'static str) {
        let t = |j, e| self.t(j, e);
        match state {
            Readiness::NeedsTrust => (
                t("信頼待ち", "Trust required"),
                t(
                    "端末をロック解除し、「このコンピュータを信頼しますか？」で「信頼」を選んで再検索してください。",
                    "Unlock the device, tap Trust on the device, then rescan.",
                ),
            ),
            Readiness::NeedsUnlock => (
                t("信頼状態を確認できません", "Trust unconfirmed"),
                t(
                    "ペアリング記録はあります。端末のロックを解除し、Apple Devices での認識を確認して再検索してください。",
                    "A pairing record exists. Unlock the device, check Apple Devices and rescan.",
                ),
            ),
            Readiness::MissingDriver => (
                t("USB ドライバーを利用できません", "Driver unavailable"),
                t(
                    "libusb0.dll を読み込めません。管理者に相談するか、AirPlay を使ってください。",
                    "Cannot load libusb0.dll. Contact your administrator or use AirPlay.",
                ),
            ),
            Readiness::Candidate => (
                t("信頼済み", "Trusted"),
                t(
                    "接続時にドライバーを再確認します。接続中は Apple Devices などの USB 機能が一時的に使えない場合があります。",
                    "The driver will be checked again. Apple Devices and other USB features may be unavailable during capture.",
                ),
            ),
            Readiness::Blocked => (
                t("フィルターが競合", "Filter conflict"),
                t(
                    "USB フィルターが競合するため接続できません。管理者に相談するか、AirPlay を使ってください。",
                    "Conflicting USB filters block capture. Contact your administrator or use AirPlay.",
                ),
            ),
            Readiness::UnknownFilter => (
                t("フィルターを確認できません", "Filter not verified"),
                t(
                    "フィルターの状態を確認できないため接続を保留しました。管理者に相談してください。",
                    "Capture is blocked because the USB filter could not be verified. Contact your administrator.",
                ),
            ),
            Readiness::Unsupported => (
                t("対象外", "Unsupported"),
                t(
                    "この端末は対象外です。iPhone または iPad を接続してください。",
                    "This device is unsupported. Connect an iPhone or iPad.",
                ),
            ),
            Readiness::UnknownDevice => (
                t("端末を識別できません", "Unknown device"),
                t(
                    "端末を識別できません。Apple Devices での認識を確認して再検索してください。",
                    "Check whether Apple Devices recognizes this device, then rescan.",
                ),
            ),
        }
    }

    pub(super) fn recovery(&self, code: Failure) -> &'static str {
        let t = |j, e| self.t(j, e);
        match code {
            Failure::UsbScan => t(
                "USB の検索に失敗しました。Apple Devices で端末を確認し、ほかの接続を終了して再検索してください。",
                "USB search failed. Check Apple Devices, close other connections and rescan.",
            ),
            Failure::UsbTrust => t(
                "端末のロックを解除し、信頼設定を確認して再検索してください。",
                "Unlock the device, verify trust and rescan.",
            ),
            Failure::UsbDriver => t(
                "USB ドライバーを確認できません。管理者に相談するか、AirPlay を使ってください。",
                "USB driver not verified. Contact your administrator or use AirPlay.",
            ),
            Failure::UsbCapture => t(
                "USB の接続を維持できません。ケーブルと Apple Devices での認識を確認してください。",
                "USB capture failed. Check the cable and Apple Devices.",
            ),
            Failure::UsbRestore => t(
                "USB の復元を確認できません。再接続前に Apple Devices での認識を確認してください。",
                "USB restoration was not confirmed. Check Apple Devices before reconnecting.",
            ),
            Failure::Shutdown => t(
                "受信を正常に終了できませんでした。停止を確認してから再度開始してください。",
                "The receiver did not exit normally. Check that it stopped before restarting.",
            ),
            Failure::Discovery => t(
                "受信先を公開できません。同じ LAN への接続と Bonjour または mDNS の利用可否を確認してください。",
                "Cannot advertise the receiver. Check the LAN connection and Bonjour or mDNS availability.",
            ),
            Failure::Video => t(
                "映像を処理できません。再接続し、続く場合はデコーダーとグラフィックス環境を確認してください。",
                "Video processing failed. Reconnect, then check the decoder and graphics driver if it persists.",
            ),
            Failure::Protocol => t(
                "受信プログラムとの通信が途切れました。再接続し、続く場合は診断を保存してください。",
                "The connection to the receiver was lost. Reconnect or save diagnostics if it persists.",
            ),
            Failure::MissingReceiver => t(
                "受信プログラムがありません。開発版 ZIP 単体ではテスト映像のみ使えます。README のビルド手順を確認してください。",
                "Receiver missing. The standalone ZIP supports Test only. See the receiver build steps in README.",
            ),
            Failure::Disabled => t(
                "受信がオフです。E で有効にしてから開始してください。",
                "Reception is off. Press E to enable it before starting.",
            ),
            Failure::ApprovalExpired => t(
                "承認期限が切れました。再度開始し、30 秒以内に承認してください。",
                "Approval expired. Start again and approve within 30 seconds.",
            ),
            Failure::NoVideo => t(
                "映像データ未受信。接続をやり直し、端末でホーム画面を表示してください。",
                "No video data received. Reconnect and show the Home Screen on your device.",
            ),
            Failure::UsbDisconnected => t(
                "選択した端末が見つかりません。ケーブルを接続し直し、USB を再検索してください。",
                "The selected device disconnected. Reconnect the cable and rescan.",
            ),
            Failure::Busy => t(
                "別の接続が使用中です。ほかのミラーリングを終了して再検索してください。",
                "Device busy. End the other mirroring session and rescan.",
            ),
            Failure::UsbNotReady => t(
                "USB の準備が完了していません。Apple Devices での認識を確認し、時間を置いて再検索してください。",
                "USB is not ready. Check Apple Devices, wait a moment and rescan.",
            ),
            Failure::Start => t(
                "受信プログラムを起動できません。実行権限と必要な DLL を確認してください。",
                "Cannot start the receiver. Check permissions and required DLLs.",
            ),
            Failure::StartTimeout if self.model.source == Source::Usb => t(
                "USB の検索がタイムアウトしました。ケーブルを確認して再検索してください。",
                "USB search timed out. Check your cable and rescan.",
            ),
            Failure::StartTimeout => t(
                "受信の準備がタイムアウトしました。GStreamer のプラグインと LAN 接続を確認してください。",
                "Startup timed out. Check GStreamer plugins and your LAN connection.",
            ),
        }
    }
}
