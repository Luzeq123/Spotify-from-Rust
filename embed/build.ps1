param([Parameter(Mandatory=$true)][string]$Destination,[string]$Archive)
$ErrorActionPreference="Stop"
$cache=Join-Path $env:TEMP ("SpotifyRust-"+[guid]::NewGuid())
New-Item -ItemType Directory -Path $cache|Out-Null
if(!$Archive){
    $Archive=Join-Path $cache 'sdk.zip'
    Invoke-WebRequest -UseBasicParsing 'https://api.nuget.org/v3-flatcontainer/microsoft.web.webview2/1.0.2903.40/microsoft.web.webview2.1.0.2903.40.nupkg' -OutFile $Archive
}
if((Get-FileHash $Archive).Hash -ne 'EF128016DD1E51C59178C827ED5B8AA3322C57AFA8675D930F8109505542AD74'){throw 'WebView2 SDK digest mismatch'}
Expand-Archive $Archive -DestinationPath $cache
$d=(New-Item -ItemType Directory -Force (Join-Path $Destination Playback)).FullName
Copy-Item "$cache\lib\net462\Microsoft.Web.WebView2.Core.dll","$cache\lib\net462\Microsoft.Web.WebView2.WinForms.dll","$cache\runtimes\win-x64\native\WebView2Loader.dll","$cache\LICENSE.txt","$cache\NOTICE.txt","$PSScriptRoot\player.html" $d -Force
& "$env:WINDIR\Microsoft.NET\Framework64\v4.0.30319\csc.exe" /nologo /target:winexe /platform:x64 "/out:$d\Player.exe" "/r:$d\Microsoft.Web.WebView2.Core.dll" "/r:$d\Microsoft.Web.WebView2.WinForms.dll" "$PSScriptRoot\Player.cs"
if($LASTEXITCODE){throw 'Player build failed'}
