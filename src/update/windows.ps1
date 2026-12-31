$ErrorActionPreference = 'Stop'
$launch = $env:MEWSYNTHVX_UPDATE_OLD
$editorId = [int]$env:MEWSYNTHVX_UPDATE_PID
try {
    # Windows PowerShell 5.1 can throw if the editor exits between PID
    # lookup and subscribing to Exited. Only poll for presence, so either
    # exit timing (including before this script starts) means success.
    while ($editorId -gt 0 -and $null -ne (Get-Process -Id $editorId -ErrorAction Ignore)) {
        Start-Sleep -Milliseconds 100
    }
    $components = 'standalone'
    foreach ($vst in "$env:CommonProgramFiles\VST3", "$env:LOCALAPPDATA\Programs\Common\VST3") {
        if ((Test-Path -LiteralPath "$vst\MewSynthVX Plugin.vst3") -or (Test-Path -LiteralPath "$vst\MewSynthVX ARA.vst3")) {
            $components += ',vst3'
            break
        }
    }
    $setup = Start-Process -Verb RunAs -FilePath $env:MEWSYNTHVX_UPDATE_SETUP -ArgumentList "/VERYSILENT /SUPPRESSMSGBOXES /NORESTART /NOCLOSEAPPLICATIONS /COMPONENTS=$components" -WindowStyle Hidden -Wait -PassThru
    if ($setup.ExitCode -ne 0) { throw "$env:MEWSYNTHVX_UPDATE_EXIT_CODE $($setup.ExitCode)" }
    $launch = "$env:ProgramFiles\MewSynthVX\MewSynthVX.exe"
} catch {
    (New-Object -ComObject WScript.Shell).Popup($_.Exception.Message, 0, $env:MEWSYNTHVX_UPDATE_FAILURE, 16)
} finally {
    Remove-Item -LiteralPath $env:MEWSYNTHVX_UPDATE_SETUP -Force -ErrorAction SilentlyContinue
    Remove-Item -LiteralPath $env:MEWSYNTHVX_UPDATE_DIR -ErrorAction SilentlyContinue
    if ($env:MEWSYNTHVX_UPDATE_PROJECT) {
        Start-Process -FilePath $launch -ArgumentList ('"' + $env:MEWSYNTHVX_UPDATE_PROJECT + '"')
    } else {
        Start-Process -FilePath $launch
    }
}
