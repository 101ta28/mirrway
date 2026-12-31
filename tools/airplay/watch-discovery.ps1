# Listen only. Do not store packets, network addresses or device names.
param([ValidateRange(1,300)][int]$Seconds=60)
$ErrorActionPreference='Stop'
$wifi=@([Net.NetworkInformation.NetworkInterface]::GetAllNetworkInterfaces() |
    Where-Object { $_.OperationalStatus -eq 'Up' -and $_.NetworkInterfaceType -eq 'Wireless80211' })
if ($wifi.Count -ne 1) { throw 'Expected one active Wi-Fi interface' }
$props=$wifi[0].GetIPProperties()
$addresses=$props.UnicastAddresses.Address
$local=@($addresses | ForEach-Object { [BitConverter]::ToString($_.GetAddressBytes()) })
$sockets=@()
try {
    foreach ($family in 'InterNetwork','InterNetworkV6') {
        $address=$addresses | Where-Object AddressFamily -eq $family | Select-Object -First 1
        if (!$address) { continue }
        $v4=$family -eq 'InterNetwork'
        $s=[Net.Sockets.UdpClient]::new($address.AddressFamily)
        $sockets+=$s
        $s.ExclusiveAddressUse=$false
        $s.Client.SetSocketOption('Socket','ReuseAddress',$true)
        $any=if ($v4) { [Net.IPAddress]::Any } else { [Net.IPAddress]::IPv6Any }
        $s.Client.Bind([Net.IPEndPoint]::new($any,5353))
        if ($v4) {
            $s.JoinMulticastGroup([Net.IPAddress]::Parse('224.0.0.251'),$address)
        } else {
            $s.JoinMulticastGroup($props.GetIPv6Properties().Index,[Net.IPAddress]::Parse('ff02::fb'))
        }
        Write-Output "Listening on $family"
    }
    if (!$sockets.Count) { throw 'Wi-Fi has no usable addresses' }
    $queries=0
    $responses=0
    $outside=$false
    $timer=[Diagnostics.Stopwatch]::StartNew()
    while ($timer.Elapsed.TotalSeconds -lt $Seconds) {
        foreach ($s in $sockets) {
            if (!$s.Available) { continue }
            $ep=$null
            $b=$s.Receive([ref]$ep)
            if ($b.Length -lt 12) { continue }
            $ours=$local -contains [BitConverter]::ToString($ep.Address.GetAddressBytes())
            $reply=($b[2] -band 128) -ne 0
            if (!$ours) { $outside=$true }
            # A packet can carry several questions and known answers.
            # These counts are hints, not per-device or end-to-end results.
            $text=[Text.Encoding]::ASCII.GetString($b)
            if (!$ours -and !$reply -and $text -match '_airplay|_raop') {
                $queries++
                Write-Output 'External AirPlay/RAOP query observed'
            }
            if ($ours -and $reply -and $text -match '_airplay|_raop') {
                $responses++
                Write-Output 'Local AirPlay/RAOP response observed'
            }
        }
        Start-Sleep -Milliseconds 15
    }
    Write-Output "External mDNS present=$outside, external search packets=$queries, local response packets=$responses"
} finally {
    foreach ($s in $sockets) { $s.Close() }
}
