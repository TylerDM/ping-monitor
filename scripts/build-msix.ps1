<#
.SYNOPSIS
    Builds a release exe and packages it as target\msix\PingMonitor.msix, the
    package uploaded to the Microsoft Store.

.DESCRIPTION
    The package's version comes from Cargo.toml (as X.Y.Z.0: the Store wants
    the last part zero), its identity from installer\msix\store.json, and its
    logos are drawn from assets\app.ico. The package is unsigned: the Store
    signs it after certification.

    -Register also registers the staged package for the current user, so you
    can try the packaged app without signing it. That needs Developer Mode
    (Settings > System > For developers), and the MSI-installed copy must not
    be running, since only one copy runs at a time. Remove it again with
    Get-AppxPackage *PingTrayMonitor* | Remove-AppxPackage.

.EXAMPLE
    ./scripts/build-msix.ps1 -Register
#>
param([switch]$Register)
$ErrorActionPreference = 'Stop'
$root = Split-Path $PSScriptRoot

Push-Location $root
try {
    $version = (Select-String -Path Cargo.toml -Pattern '^version\s*=\s*"([^"]+)"').Matches[0].Groups[1].Value
    $store = Get-Content installer\msix\store.json -Raw | ConvertFrom-Json

    cargo build --release --locked
    if ($LASTEXITCODE -ne 0) { throw 'cargo build failed' }

    $out = Join-Path $root 'target\msix'
    $layout = Join-Path $out 'layout'
    if ($Register) {
        # A package registered from the layout locks it; take it away first.
        Get-AppxPackage -Name $store.identityName | Remove-AppxPackage
    }
    if (Test-Path $layout) { Remove-Item -Recurse -Force $layout }
    New-Item -ItemType Directory -Force "$layout\Assets" | Out-Null

    Copy-Item target\release\ping-monitor.exe $layout

    $manifest = (Get-Content installer\msix\AppxManifest.xml -Raw).
        Replace('$(Version)', "$version.0").
        Replace('$(IdentityName)', [Security.SecurityElement]::Escape($store.identityName)).
        Replace('$(Publisher)', [Security.SecurityElement]::Escape($store.publisher)).
        Replace('$(PublisherDisplayName)', [Security.SecurityElement]::Escape($store.publisherDisplayName))
    [IO.File]::WriteAllText("$layout\AppxManifest.xml", $manifest)

    # The logos, scaled down from the icon's 256 px image.
    Add-Type -AssemblyName System.Drawing
    $icon = [Drawing.Icon]::new((Join-Path $root 'assets\app.ico'), 256, 256)
    $source = $icon.ToBitmap()
    foreach ($logo in @{ Square44x44Logo = 44; Square150x150Logo = 150; StoreLogo = 50 }.GetEnumerator()) {
        $bitmap = [Drawing.Bitmap]::new($logo.Value, $logo.Value)
        $graphics = [Drawing.Graphics]::FromImage($bitmap)
        $graphics.InterpolationMode = [Drawing.Drawing2D.InterpolationMode]::HighQualityBicubic
        $graphics.PixelOffsetMode = [Drawing.Drawing2D.PixelOffsetMode]::HighQuality
        $graphics.DrawImage($source, 0, 0, $logo.Value, $logo.Value)
        $graphics.Dispose()
        $bitmap.Save("$layout\Assets\$($logo.Key).png", [Drawing.Imaging.ImageFormat]::Png)
        $bitmap.Dispose()
    }
    $source.Dispose()
    $icon.Dispose()

    # makeappx comes with the Windows SDK; take the newest.
    $makeappx = Get-ChildItem "${env:ProgramFiles(x86)}\Windows Kits\10\bin\*\x64\makeappx.exe" |
        Sort-Object { [version]$_.Directory.Parent.Name } |
        Select-Object -Last 1
    if (-not $makeappx) { throw 'makeappx.exe not found: install the Windows SDK' }

    $package = Join-Path $out 'PingMonitor.msix'
    & $makeappx.FullName pack /o /h SHA256 /d $layout /p $package | Out-Null
    if ($LASTEXITCODE -ne 0) { throw 'makeappx pack failed' }
    Write-Host "Built $package (version $version.0, identity $($store.identityName))"

    if ($Register) {
        Add-AppxPackage -Register "$layout\AppxManifest.xml"
        $family = (Get-AppxPackage -Name $store.identityName).PackageFamilyName
        Write-Host "Registered. Start it from the Start menu, or: explorer.exe shell:AppsFolder\$family!PingMonitor"
    }
} finally {
    Pop-Location
}
