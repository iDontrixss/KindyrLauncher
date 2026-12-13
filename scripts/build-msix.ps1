#requires -Version 7
<#
.SYNOPSIS
  Compila el build de Microsoft Store y lo empaqueta como .msix (sin firmar: la Store lo firma al certificarlo).
.EXAMPLE
  pwsh scripts/build-msix.ps1
  pwsh scripts/build-msix.ps1 -SkipBuild     # solo vuelve a empaquetar
#>
param([switch]$SkipBuild)

$ErrorActionPreference = 'Stop'
$root = Split-Path $PSScriptRoot -Parent
$app = Join-Path $root 'app'
$msix = Join-Path $app 'msix'
$target = Join-Path $app 'src-tauri/target-msstore'
$out = Join-Path $target 'msix'
$layout = Join-Path $out 'layout'

function Invoke-Tool([string]$Exe) {
  & $Exe @args
  if ($LASTEXITCODE -ne 0) { throw "$(Split-Path $Exe -Leaf) terminó con código $LASTEXITCODE" }
}

# Herramientas del SDK de Windows (la versión más nueva instalada).
$sdk = Get-ChildItem "${env:ProgramFiles(x86)}/Windows Kits/10/bin/10.*/x64/makeappx.exe" -ErrorAction SilentlyContinue |
  Sort-Object { [version]$_.Directory.Parent.Name } | Select-Object -Last 1
if (-not $sdk) { throw 'Falta el SDK de Windows 10/11 (makeappx.exe).' }
$makeappx = $sdk.FullName
$makepri = Join-Path $sdk.DirectoryName 'makepri.exe'

# Versión: la Store exige cuatro números, el primero distinto de 0 y el cuarto 0.
# a.b.c-beta.n -> (a+1).b.(c*100+n).0 ; la final a.b.c -> (a+1).b.(c*100+99).0
$version = (Get-Content (Join-Path $app 'src-tauri/tauri.conf.json') -Raw | ConvertFrom-Json).version
if ($version -notmatch '^(\d+)\.(\d+)\.(\d+)(?:-beta\.(\d+))?$') { throw "Versión no reconocida: $version" }
$beta = if ($Matches[4]) { [int]$Matches[4] } else { 99 }
if ($Matches[4] -and $beta -gt 98) { throw 'El número de beta no puede pasar de 98.' }
$msixVersion = '{0}.{1}.{2}.0' -f ([int]$Matches[1] + 1), [int]$Matches[2], ([int]$Matches[3] * 100 + $beta)

if (-not $SkipBuild) {
  Push-Location $app
  $previousTarget = $env:CARGO_TARGET_DIR
  try {
    $env:CARGO_TARGET_DIR = $target
    # El "--" va entre comillas y se llama a node: PowerShell y el atajo pnpm.ps1 se lo comen si no.
    Invoke-Tool node node_modules/@tauri-apps/cli/tauri.js build --no-bundle -c msix/tauri.msstore.conf.json --features store '--' --no-default-features --locked
  }
  finally {
    $env:CARGO_TARGET_DIR = $previousTarget
    Pop-Location
  }
}
$exe = Join-Path $target 'release/KindyrLauncher.exe'
if (-not (Test-Path $exe)) { throw "No está $exe. Compila sin -SkipBuild." }

if (Test-Path $layout) { Remove-Item $layout -Recurse -Force }
New-Item -ItemType Directory -Force (Join-Path $layout 'Assets') | Out-Null
Copy-Item $exe $layout
# GPL: la licencia y los avisos de terceros viajan con el binario.
Copy-Item (Join-Path $root 'LICENSE'), (Join-Path $root 'THIRD_PARTY_NOTICES.md') $layout

# Logos del paquete a partir del logo de 500x500.
Add-Type -AssemblyName System.Drawing
$source = [System.Drawing.Image]::FromFile((Join-Path $app 'ui-kindyr/assets/logo-dark.png'))
function Save-Logo([string]$Name, [int]$Size) {
  $bitmap = [System.Drawing.Bitmap]::new($Size, $Size)
  $graphics = [System.Drawing.Graphics]::FromImage($bitmap)
  $graphics.InterpolationMode = 'HighQualityBicubic'
  $graphics.PixelOffsetMode = 'HighQuality'
  $graphics.DrawImage($source, 0, 0, $Size, $Size)
  $bitmap.Save((Join-Path $layout "Assets/$Name.png"), [System.Drawing.Imaging.ImageFormat]::Png)
  $graphics.Dispose(); $bitmap.Dispose()
}
foreach ($logo in @{ Square44x44Logo = 44; Square150x150Logo = 150; StoreLogo = 50 }.GetEnumerator()) {
  foreach ($scale in 100, 125, 150, 200, 400) {
    Save-Logo "$($logo.Key).scale-$scale" ([int][math]::Round($logo.Value * $scale / 100))
  }
}
foreach ($size in 16, 20, 24, 30, 32, 36, 40, 48, 60, 64, 72, 80, 96, 256) {
  foreach ($form in '', '_altform-unplated', '_altform-lightunplated') {
    Save-Logo "Square44x44Logo.targetsize-$size$form" $size
  }
}
$source.Dispose()

$identity = Get-Content (Join-Path $msix 'identity.json') -Raw | ConvertFrom-Json
$manifest = Get-Content (Join-Path $msix 'AppxManifest.xml') -Raw
foreach ($key in 'IdentityName', 'Publisher', 'PublisherDisplayName', 'DisplayName') {
  if (-not $identity.$key) { throw "Falta $key en app/msix/identity.json" }
  $manifest = $manifest.Replace("{{$key}}", [System.Security.SecurityElement]::Escape($identity.$key))
}
$manifest = $manifest.Replace('{{Version}}', $msixVersion)
$manifestPath = Join-Path $layout 'AppxManifest.xml'
Set-Content $manifestPath $manifest -Encoding utf8

# resources.pri: sin él Windows no elige las variantes de escala y tamaño de los logos.
$priConfig = Join-Path $out 'priconfig.xml'
Invoke-Tool $makepri createconfig /cf $priConfig /dq en-US /o | Out-Null
[xml]$config = Get-Content $priConfig -Raw
# Un solo resources.pri: sin paquetes de recursos separados por idioma o escala.
$packaging = $config.SelectSingleNode('/resources/packaging')
if ($packaging) { $config.resources.RemoveChild($packaging) | Out-Null; $config.Save($priConfig) }
Invoke-Tool $makepri new /pr $layout /cf $priConfig /mn $manifestPath /of (Join-Path $layout 'resources.pri') /o | Out-Null

$package = Join-Path $out "KindyrLauncher_$($msixVersion)_x64.msix"
Invoke-Tool $makeappx pack /d $layout /p $package /o | Out-Null

$hash = (Get-FileHash $package -Algorithm SHA256).Hash
"Paquete: $package"
"Versión: $version -> $msixVersion"
"SHA256:  $hash"
if (($identity.IdentityName + $identity.Publisher + $identity.PublisherDisplayName) -match 'CHANGE-ME') {
  Write-Warning 'identity.json aún tiene CHANGE-ME: la Store rechazará este paquete.'
}
