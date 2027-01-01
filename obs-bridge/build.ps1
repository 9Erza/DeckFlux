# Run with PowerShell 7 and Visual Studio C++ Build Tools (x64).
param([switch]$Test)
$ErrorActionPreference = 'Stop'
$PSNativeCommandUseErrorActionPreference = $true
$out = New-Item -ItemType Directory -Force "$PSScriptRoot/../target/obs"
Push-Location $out
try {
    $vs = & "${env:ProgramFiles(x86)}\Microsoft Visual Studio\Installer\vswhere.exe" -latest -products '*' -requires Microsoft.VisualStudio.Component.VC.Tools.x86.x64 -property installationPath
    cmd /c "call `"$vs\Common7\Tools\VsDevCmd.bat`" -arch=x64 -no_logo && set" | ForEach-Object {
        if ($_ -match '^([^=]+)=(.*)$') { [Environment]::SetEnvironmentVariable($Matches[1],$Matches[2]) }
    }
    if (!(Test-Path sdk)) {
        git clone --quiet --depth 1 --branch 33.1.0 --filter=blob:none --sparse https://github.com/obsproject/obs-studio.git sdk
        git -C sdk sparse-checkout set libobs frontend/api
    }
    if ((git -C sdk rev-parse HEAD) -ne '5c7e065d5724090b2f13a6d271f3cc4236b8e6b8') { throw 'Unexpected SDK' }
    if (!(Test-Path obs.zip)) {
        curl.exe -fsSL --retry 3 https://github.com/obsproject/obs-studio/releases/download/33.1.0/OBS-Studio-33.1.0-Windows-x64.zip -o obs.zip
    }
    if ((Get-FileHash obs.zip).Hash -ne '1b2d33a68e3177683ea16e317952d6174628b396e4470c2ecbec28ba7bd87824') { throw 'Unexpected OBS archive' }
    tar -xf obs.zip bin/64bit
    foreach ($dll in 'obs','obs-frontend-api') {
        "LIBRARY $dll.dll","EXPORTS" | Set-Content "$dll.def" -Encoding ascii
        dumpbin /nologo /exports "bin/64bit/$dll.dll" | ForEach-Object {
            if ($_ -match '^\s+\d+\s+[a-f0-9]+\s+[a-f0-9]{8}\s+(\w+)\b') { $Matches[1] }
        } | Add-Content "$dll.def" -Encoding ascii
        lib /nologo /machine:x64 "/def:$dll.def" "/out:$dll.lib"
    }
    '#define OBS_RELEASE_CANDIDATE 0','#define OBS_BETA 0' | Set-Content obsconfig.h
    $flags = '/nologo','/std:c++20','/EHsc','/utf-8','/O2','/MD','/W4','/WX','/I.','/external:Isdk/libobs','/external:Isdk/frontend/api','/external:W0'
    cl @flags /LD "$PSScriptRoot/bridge.cpp" obs.lib obs-frontend-api.lib user32.lib advapi32.lib /link /Brepro /out:deckflux-obs.dll
    if ($Test) {
        cl @flags /LD /DBRIDGE_TEST "$PSScriptRoot/bridge.cpp" "$PSScriptRoot/frontend-test.cpp" obs.lib user32.lib advapi32.lib /link /out:test.dll
        cl @flags "$PSScriptRoot/host.cpp" obs.lib user32.lib /link /out:host.exe
        $env:PATH = "$PWD/bin/64bit;$env:PATH"
        $env:DECKFLUX_TEST_HOST = "$PWD/host.exe"
        cargo test --locked --manifest-path ../../Cargo.toml -p deckflux-platform bridge_host -- --ignored --nocapture
    }
} finally { Pop-Location }
