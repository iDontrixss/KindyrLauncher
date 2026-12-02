# Ejecuta en local los mismos pasos que .github/workflows/ci.yml, en el mismo orden.
# Uso (desde cualquier sitio):  pwsh -File <raiz>\scripts\ci-local.ps1
# Sale con el codigo de salida del primer paso que falle (0 si todo pasa).
# No ejecuta release.yml (necesita secretos y firma).

$ErrorActionPreference = 'Continue'
$root = Split-Path -Parent $PSScriptRoot
$tauri = Join-Path $root 'app\src-tauri'
$app = Join-Path $root 'app'
$results = New-Object System.Collections.Generic.List[object]

function Invoke-Step {
    param(
        [string]$Name,
        [string]$Dir,
        [string]$Exe,
        [string[]]$CmdArgs
    )
    Write-Host ""
    Write-Host "=== $Name ==="
    Write-Host "    ($Dir) $Exe $($CmdArgs -join ' ')"
    $sw = [System.Diagnostics.Stopwatch]::StartNew()
    Push-Location $Dir
    try {
        & $Exe @CmdArgs
        $code = $LASTEXITCODE
    } catch {
        Write-Host "    no se pudo ejecutar '$Exe': $($_.Exception.Message)"
        $code = 127
    } finally {
        Pop-Location
    }
    $sw.Stop()
    $status = if ($code -eq 0) { 'OK' } else { "FALLO ($code)" }
    $results.Add([pscustomobject]@{ Paso = $Name; Estado = $status; Segundos = [int]$sw.Elapsed.TotalSeconds })
    Write-Host "    -> $status en $([int]$sw.Elapsed.TotalSeconds) s"
    if ($code -ne 0) {
        Write-Host ""
        Write-Host "Resumen hasta el fallo:"
        $results | Format-Table -AutoSize | Out-String | Write-Host
        exit $code
    }
}

# --- Workspace Rust (raiz) ---
Invoke-Step 'cargo clippy --workspace --all-targets' $root 'cargo' @('clippy', '--workspace', '--all-targets')
Invoke-Step 'cargo test --workspace' $root 'cargo' @('test', '--workspace')

# --- App Tauri (app/src-tauri) ---
Invoke-Step 'app: cargo check --all-targets' $tauri 'cargo' @('check', '--all-targets')
Invoke-Step 'app: cargo clippy --all-targets' $tauri 'cargo' @('clippy', '--all-targets')
Invoke-Step 'app: cargo test' $tauri 'cargo' @('test')

# --- Dependencias, auditoria y cobertura IPC ---
Invoke-Step 'pnpm install --frozen-lockfile (app)' $app 'pnpm' @('install', '--frozen-lockfile')
# Sin --ignore-registry-errors (igual que ci.yml, S1-08): un fallo del registro rompe el paso.
Invoke-Step 'pnpm audit (app)' $app 'pnpm' @('audit', '--prod', '--audit-level', 'high')

# cargo-audit: CI instala la version fijada con --locked. Local: solo si falta esa version.
$auditVersion = (& cargo audit --version 2>$null) -join ' '
if ($auditVersion -notmatch '0\.23\.0') {
    Invoke-Step 'instalar cargo-audit 0.23.0' $root 'cargo' @('install', 'cargo-audit', '--version', '0.23.0', '--locked')
}
Invoke-Step 'cargo audit (workspace raiz)' $root 'cargo' @('audit', '--file', 'Cargo.lock')
Invoke-Step 'cargo audit (app/src-tauri)' $root 'cargo' @('audit', '--file', 'app/src-tauri/Cargo.lock')

Invoke-Step 'cobertura IPC' $root 'node' @('scripts/cobertura-ipc.mjs')
Invoke-Step 'traducciones (i18n)' $root 'node' @('scripts/i18n-check.mjs')
Invoke-Step 'innerHTML (trinquete)' $root 'node' @('scripts/check-innerhtml.mjs')

Write-Host ""
Write-Host "Todos los pasos OK."
$results | Format-Table -AutoSize | Out-String | Write-Host

# Informativo, igual que el job security-pending de ci.yml: no cambia el codigo de salida.
# Algunos tests #[ignore] usan red real (Adoptium, Modrinth, Maven de Forge) y bugs de seguridad abiertos.
Write-Host ""
Write-Host "=== informativo: cargo test --workspace -- --ignored (no bloquea) ==="
Push-Location $root
try {
    & cargo test --workspace -- --ignored
    if ($LASTEXITCODE -ne 0) { Write-Host "    AVISO: hay tests ignorados que fallan (bugs abiertos o red no disponible)." }
} catch {
    Write-Host "    no se pudo ejecutar cargo: $($_.Exception.Message)"
} finally {
    Pop-Location
}
exit 0
