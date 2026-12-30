param(
    [ValidateSet('release', 'fast')]
    [string]$Profile = 'release'
)

$ErrorActionPreference = 'Stop'
$ProgressPreference = 'SilentlyContinue'
if ($PSVersionTable.PSVersion.Major -ge 7) {
    $PSNativeCommandUseErrorActionPreference = $true
}
$Utf8NoBom = [System.Text.UTF8Encoding]::new($false)
[Console]::InputEncoding = $Utf8NoBom
[Console]::OutputEncoding = $Utf8NoBom
$global:OutputEncoding = $Utf8NoBom
$env:PYTHONUTF8 = '1'
$env:PYTHONIOENCODING = 'utf-8'

$root = Split-Path -Parent $PSScriptRoot
$binDir = Join-Path $root "target/$Profile"
$dist = Join-Path $root 'dist'
[void][IO.Directory]::CreateDirectory($dist)
$archive = Join-Path $dist 'MewSynthVX-windows-x86_64-portable.zip'
$resources = (Resolve-Path -LiteralPath (Join-Path $binDir 'std-resources')).ProviderPath
$files = [ordered]@{
    'MewSynthVX.Cli.exe' = Join-Path $binDir 'mewsynthvx-cli.exe'
    'MewSynthVX.exe' = Join-Path $binDir 'mewsynthvx.exe'
    'LICENSE' = Join-Path $root 'LICENSE'
    'THIRD-PARTY-NOTICES.txt' = Join-Path $root 'THIRD-PARTY-NOTICES.txt'
}
foreach ($resource in Get-ChildItem -LiteralPath $resources -Recurse -File) {
    $name = [IO.Path]::GetRelativePath($binDir, $resource.FullName).Replace('\', '/')
    $files[$name] = $resource.FullName
}
if (-not $files.Contains('std-resources/r1/r1_llsm2.dll')) {
    throw 'Missing R1 renderer in std-resources'
}
$temp = Join-Path $dist ([IO.Path]::GetRandomFileName())
try {
    $zip = [IO.Compression.ZipFile]::Open($temp, [IO.Compression.ZipArchiveMode]::Create)
    try {
        foreach ($file in $files.GetEnumerator()) {
            [void][IO.Compression.ZipFileExtensions]::CreateEntryFromFile($zip, $file.Value, $file.Key)
        }
    } finally {
        $zip.Dispose()
    }
    [IO.File]::Move($temp, $archive, $true)
} finally {
    if (Test-Path -LiteralPath $temp) {
        Remove-Item -LiteralPath $temp
    }
}
