$ErrorActionPreference = 'Stop'
$launch = $env:MEWSYNTHVX_UPDATE_OLD
try {
    Wait-Process -Id $env:MEWSYNTHVX_UPDATE_PID -ErrorAction SilentlyContinue
    $components = 'standalone'
    foreach ($vst in "$env:CommonProgramFiles\VST3", "$env:LOCALAPPDATA\Programs\Common\VST3") {
        if ((Test-Path "$vst\MewSynthVX Plugin.vst3") -or (Test-Path "$vst\MewSynthVX ARA.vst3")) {
            $components += ',vst3'
            break
        }
    }
    $setup = Start-Process -Verb RunAs -FilePath $env:MEWSYNTHVX_UPDATE_SETUP -ArgumentList "/VERYSILENT /SUPPRESSMSGBOXES /NORESTART /NOCLOSEAPPLICATIONS /COMPONENTS=$components" -WindowStyle Hidden -Wait -PassThru
    if ($setup.ExitCode -ne 0) { throw "Installer exited with code $($setup.ExitCode)." }
    $launch = "$env:ProgramFiles\MewSynthVX\MewSynthVX.exe"
} catch {
    (New-Object -ComObject WScript.Shell).Popup($_.Exception.Message, 0, 'MewSynthVX update failed', 16)
} finally {
    Remove-Item -LiteralPath $env:MEWSYNTHVX_UPDATE_SETUP -Force -ErrorAction SilentlyContinue
    Remove-Item -LiteralPath $env:MEWSYNTHVX_UPDATE_DIR -ErrorAction SilentlyContinue
    if ($env:MEWSYNTHVX_UPDATE_PROJECT) {
        Start-Process -FilePath $launch -ArgumentList ('"' + $env:MEWSYNTHVX_UPDATE_PROJECT + '"')
    } else {
        Start-Process -FilePath $launch
    }
}
