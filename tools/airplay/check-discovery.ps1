# Run only on an authorized test LAN. This starts a short-lived PIN receiver.
# Check local Wi-Fi multicast, without printing packets or device identifiers.
param([switch]$CheckOnly)
$ErrorActionPreference='Stop'
# With multiple eligible adapters the receiver may choose a different LAN.
$eligible=@([Net.NetworkInformation.NetworkInterface]::GetAllNetworkInterfaces() |
    Where-Object {
        $_.OperationalStatus -eq 'Up' -and $_.SupportsMulticast -and
        $_.NetworkInterfaceType -in 'Wireless80211','Ethernet' -and
        $_.GetIPProperties().GatewayAddresses.Address.AddressFamily -contains 'InterNetwork'
    })
if ($eligible.Count -ne 1 -or $eligible[0].NetworkInterfaceType -ne 'Wireless80211') {
    throw 'Expected one eligible Wi-Fi connection and no other active multicast LAN with an IPv4 gateway'
}
$ip=($eligible[0].GetIPProperties().UnicastAddresses | Where-Object { $_.Address.AddressFamily -eq 'InterNetwork' } | Select-Object -First 1).Address
if (!$ip) { throw 'Wi-Fi has no IPv4 address' }
$exe=(Resolve-Path "$PSScriptRoot/../../target/release/mirrway.exe").Path
if ($CheckOnly) { Write-Output 'Wi-Fi and release executable found. Receiver not started.'; return }
if (Get-Process uxplay -ErrorAction SilentlyContinue) { throw 'Stop the receiver first' }
$udp=[Net.Sockets.UdpClient]::new()
$p=$null
try {
    $udp.ExclusiveAddressUse=$false
    $udp.Client.SetSocketOption('Socket','ReuseAddress',$true)
    $udp.Client.Bind([Net.IPEndPoint]::new([Net.IPAddress]::Any,5353))
    $udp.JoinMulticastGroup([Net.IPAddress]::Parse('224.0.0.251'),$ip)
    $udp.Client.ReceiveTimeout=1000
    $p=Start-Process -FilePath $exe -ArgumentList '--airplay-check' -WindowStyle Hidden -PassThru
    $null=$p.Handle
    $ep=[Net.IPEndPoint]::new([Net.IPAddress]::Any,0)
    $timer=[Diagnostics.Stopwatch]::StartNew()
    $count=0
    while ($timer.ElapsedMilliseconds -lt 96000 -and !$p.HasExited) {
        try { $b=$udp.Receive([ref]$ep) } catch [Net.Sockets.SocketException] {
            if ($_.Exception.SocketErrorCode -ne 'TimedOut') { throw }
            continue
        }
        if (!$ep.Address.Equals($ip) -or $b.Length -lt 12 -or ($b[2] -band 128) -eq 0) { continue }
        $a=[Text.Encoding]::ASCII.GetString($b)
        if ($a.Contains('mirrway') -and $a.Contains('_airplay')) {
            Write-Output "Local AirPlay response $($timer.ElapsedMilliseconds)ms"
            $count++
        }
    }
    if (!$p.WaitForExit(10000) -or $p.ExitCode -ne 0 -or $count -lt 1) {
        throw 'Local AirPlay multicast check failed'
    }
} finally {
    $udp.Close()
    if ($p) { $p.Dispose() }
}
