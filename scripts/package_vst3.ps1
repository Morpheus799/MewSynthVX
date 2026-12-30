<#
.SYNOPSIS
Packages compiled release, fast or debug DLLs into standard Windows .vst3 bundle directories under target\vst3\.
#>
param(
    [ValidateSet("release", "fast", "debug")]
    [string]$Profile = "release"
)

$ErrorActionPreference = "Stop"

$repoRoot = Split-Path $PSScriptRoot -Parent
$manifest = Join-Path $repoRoot 'Cargo.toml'
$workspace = cargo metadata --format-version 1 --no-deps --locked --manifest-path $manifest | ConvertFrom-Json
if ($LASTEXITCODE) { throw "Cannot read Cargo metadata" }
$version = ($workspace.packages | Where-Object Name -eq 'mewsynthvx').version
if (!$version) { throw "Missing MewSynthVX version" }
$binDir = Join-Path $repoRoot "target\$Profile"
$outRoot = Join-Path $repoRoot "target\vst3"

function Write-Bundle {
    param(
        [string]$DllName,
        [string]$BundleName,
        [string]$ModuleName,
        [string]$FactoryClassesJson
    )

    $srcDll = Join-Path $binDir $DllName
    if (-not (Test-Path -LiteralPath $srcDll)) {
        throw "Built binary not found: $srcDll. Build the VST3 crates for the $Profile profile first."
    }

    $bundleRoot = Join-Path $outRoot $BundleName
    $archDir = Join-Path $bundleRoot "Contents\x86_64-win"
    $resDir = Join-Path $bundleRoot "Contents\Resources"
    New-Item -ItemType Directory -Force -Path $archDir | Out-Null
    New-Item -ItemType Directory -Force -Path $resDir | Out-Null

    Copy-Item -LiteralPath (Join-Path $binDir "std-resources") -Destination $resDir -Recurse -Force

    foreach ($notice in @('LICENSE', 'THIRD-PARTY-NOTICES.txt')) {
        Copy-Item -LiteralPath (Join-Path $repoRoot $notice) -Destination $resDir -Force
    }
    $targetVst3 = Join-Path $archDir $BundleName
    Copy-Item -LiteralPath $srcDll -Destination $targetVst3 -Force

    $desktopIni = @"
[.ShellClassInfo]
IconResource=$BundleName,0
"@
    Set-Content -LiteralPath (Join-Path $bundleRoot "desktop.ini") -Value $desktopIni -Encoding ASCII

    $moduleInfo = @"
{
  "Name": "$ModuleName",
  "Version": "$version",
  "Factory Info": {
    "Vendor": "Morpheus799",
    "URL": "https://github.com/Morpheus799/MewSynthVX",
    "E-Mail": "",
    "Flags": {
      "Unicode": true,
      "Classes Discardable": false,
      "Component Non Discardable": false
    }
  },
  "Classes": $FactoryClassesJson
}
"@
    Set-Content -LiteralPath (Join-Path $resDir "moduleinfo.json") -Value $moduleInfo -Encoding UTF8
    Write-Host "Packaged $targetVst3"
}

$pluginClasses = @"
[
    {
      "CID": "4D455753485650318F1A4B2C90010001",
      "Category": "Audio Module Class",
      "Name": "MewSynthVX Plugin",
      "Vendor": "Morpheus799",
      "Version": "$version",
      "SDKVersion": "VST 3.7.9",
      "Sub Categories": ["Instrument", "Synth"]
    },
    {
      "CID": "4D455753485643318F1A4B2C90010002",
      "Category": "Component Controller Class",
      "Name": "MewSynthVX Plugin Controller",
      "Vendor": "Morpheus799",
      "Version": "$version",
      "SDKVersion": "VST 3.7.9"
    },
    {
      "CID": "4D45575348564D318F1A4B2C90010003",
      "Category": "Plugin Compatibility Class",
      "Name": "MewSynthVX Plugin Compatibility",
      "Vendor": "Morpheus799",
      "Version": "$version",
      "SDKVersion": "VST 3.7.9"
    }
  ]
"@

$araClasses = @"
[
    {
      "CID": "4D455753485641319E2B5C3DA0010001",
      "Category": "Audio Module Class",
      "Name": "MewSynthVX ARA",
      "Vendor": "Morpheus799",
      "Version": "$version",
      "SDKVersion": "VST 3.7.9",
      "Sub Categories": ["Fx", "Tools"]
    },
    {
      "CID": "4D455753485641329E2B5C3DA0010002",
      "Category": "Component Controller Class",
      "Name": "MewSynthVX ARA Controller",
      "Vendor": "Morpheus799",
      "Version": "$version",
      "SDKVersion": "VST 3.7.9"
    },
    {
      "CID": "4D455753485641339E2B5C3DA0010003",
      "Category": "ARA Main Factory Class",
      "Name": "MewSynthVX ARA Main Factory",
      "Vendor": "Morpheus799",
      "Version": "$version",
      "SDKVersion": "VST 3.7.9"
    },
    {
      "CID": "4D455753485641349E2B5C3DA0010004",
      "Category": "Plugin Compatibility Class",
      "Name": "MewSynthVX ARA Compatibility",
      "Vendor": "Morpheus799",
      "Version": "$version",
      "SDKVersion": "VST 3.7.9"
    }
  ]
"@

Write-Bundle -DllName "mewsynthvx_plugin_vst3.dll" -BundleName "MewSynthVX Plugin.vst3" -ModuleName "MewSynthVX Plugin" -FactoryClassesJson $pluginClasses
Write-Bundle -DllName "mewsynthvx_ara_vst3.dll" -BundleName "MewSynthVX ARA.vst3" -ModuleName "MewSynthVX ARA" -FactoryClassesJson $araClasses
