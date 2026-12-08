# scripts/gate.ps1
# Mechanical gate for vox-core (Windows PowerShell 5.1+ / PowerShell 7+).
# Exit code: 0 = every check passed; 1 = at least one violation.

$ErrorActionPreference = 'Continue'

$script:GateRoot = Split-Path -Parent $PSScriptRoot
$script:FailureCount = 0
$script:PassCount = 0
$script:CheckIndex = 0

function Write-Section([string]$Title) {
    $script:CheckIndex = $script:CheckIndex + 1
    Write-Host ''
    Write-Host ("=== Check {0}/7: {1} ===" -f $script:CheckIndex, $Title) -ForegroundColor Cyan
}

function Write-Skip([string]$Message) {
    Write-Host ("  [SKIP] " + $Message) -ForegroundColor Yellow
}

function Write-Pass([string]$Message) {
    $script:PassCount = $script:PassCount + 1
    Write-Host ("  [PASS] " + $Message) -ForegroundColor Green
}

function Write-Fail([string]$Message) {
    $script:FailureCount = $script:FailureCount + 1
    Write-Host ("  [FAIL] " + $Message) -ForegroundColor Red
}

function Write-Note([string]$Message) {
    Write-Host ("  [INFO] " + $Message) -ForegroundColor DarkGray
}

function Invoke-GateCommand([string]$Label, [string]$Exe, [string[]]$Arguments) {
    Write-Note $Label
    & $Exe @Arguments 2>&1 | ForEach-Object { Write-Host ("  | " + $_) }
    return $LASTEXITCODE
}

Write-Host "vox-core mechanical gate"
Write-Host ("root : " + $script:GateRoot)
Write-Host ("time : " + (Get-Date -Format 'yyyy-MM-dd HH:mm:ss zzz'))
Write-Host ("shell: PowerShell " + $PSVersionTable.PSVersion)

# ---------------------------------------------------------------------------
# Check 1: governance documents exist and are larger than 50 bytes.
# ---------------------------------------------------------------------------
Write-Section 'Governance documents present and non-trivial (> 50 bytes)'

$governance = @(
    'AGENTS.md',
    'MASTER_TASK_BOARD.md',
    'README.md',
    'docs/ENV_BASELINE.md',
    'docs/PRD.md',
    'docs/ARCHITECTURE.md',
    'docs/CONTRACTS.md',
    'docs/INVARIANTS.md',
    'docs/ADR.md',
    'docs/GATES.md',
    'docs/UI_DESIGN.md'
)

foreach ($rel in $governance) {
    $full = Join-Path $script:GateRoot $rel
    if (-not (Test-Path -LiteralPath $full -PathType Leaf)) {
        Write-Fail ("missing governance file: " + $rel)
        continue
    }
    $size = (Get-Item -LiteralPath $full).Length
    if ($size -le 50) {
        Write-Fail ("governance file too small (" + $size + " bytes <= 50): " + $rel)
    }
    else {
        Write-Pass ($rel + " (" + $size + " bytes)")
    }
}

# ---------------------------------------------------------------------------
# Shared scan set: .rs/.ts/.tsx under crates/, apps/, bench/ (minus target, node_modules).
# ---------------------------------------------------------------------------
$scanDirs = @('crates', 'apps', 'bench')
$extensions = @('.rs', '.ts', '.tsx')
$sourceFiles = @()

foreach ($dir in $scanDirs) {
    $fullDir = Join-Path $script:GateRoot $dir
    if (-not (Test-Path -LiteralPath $fullDir)) { continue }
    $found = Get-ChildItem -LiteralPath $fullDir -Recurse -File -ErrorAction SilentlyContinue | Where-Object {
        ($extensions -contains $_.Extension) -and
        ($_.FullName -notmatch '\\target\\') -and
        ($_.FullName -notmatch '\\node_modules\\')
    }
    if ($null -ne $found) {
        $sourceFiles = $sourceFiles + @($found)
    }
}

# ---------------------------------------------------------------------------
# Check 2: 450-line ceiling per source file.
# ---------------------------------------------------------------------------
Write-Section 'Source file line ceiling (max 450 lines per file)'

$overLimit = 0
foreach ($file in $sourceFiles) {
    $lines = @(Get-Content -LiteralPath $file.FullName -ErrorAction SilentlyContinue)
    $count = $lines.Count
    if ($count -gt 450) {
        Write-Fail ("file exceeds 450 lines: " + $file.FullName + " -> " + $count + " lines")
        $overLimit = $overLimit + 1
    }
}
if ($overLimit -eq 0) {
    Write-Pass ("all " + $sourceFiles.Count + " source file(s) are <= 450 lines")
}

# ---------------------------------------------------------------------------
# Check 3: no Python inside runtime directories (crates/, apps/).
# ---------------------------------------------------------------------------
Write-Section 'Runtime boundary: no .py under crates/ or apps/'

$pyFiles = @()
foreach ($dir in @('crates', 'apps')) {
    $fullDir = Join-Path $script:GateRoot $dir
    if (-not (Test-Path -LiteralPath $fullDir)) { continue }
    $found = Get-ChildItem -LiteralPath $fullDir -Recurse -File -Filter '*.py' -ErrorAction SilentlyContinue
    if ($null -ne $found) {
        $pyFiles = $pyFiles + @($found)
    }
}
if ($pyFiles.Count -gt 0) {
    foreach ($py in $pyFiles) {
        Write-Fail ("python file inside runtime tree: " + $py.FullName)
    }
}
else {
    Write-Pass 'no .py file under crates/ or apps/'
}

# ---------------------------------------------------------------------------
# Check 4: real-time hot path static scan (non-test region only).
# ---------------------------------------------------------------------------
Write-Section 'Real-time hot path static scan (// @rt-hot-path)'

$rtFiles = @()
foreach ($file in $sourceFiles) {
    if ($file.Extension -ne '.rs') { continue }
    if (Select-String -LiteralPath $file.FullName -Pattern '// @rt-hot-path' -SimpleMatch -Quiet) {
        $rtFiles = $rtFiles + @($file)
    }
}

$forbidden = @(
    @{ Name = 'std::sync::Mutex'; Pattern = 'std::sync::Mutex' },
    @{ Name = 'Mutex::new'; Pattern = 'Mutex::new' },
    @{ Name = 'RwLock'; Pattern = 'RwLock' },
    @{ Name = 'println!'; Pattern = 'println!' },
    @{ Name = 'eprintln!'; Pattern = 'eprintln!' },
    @{ Name = 'dbg!'; Pattern = 'dbg!' },
    @{ Name = 'format!'; Pattern = 'format!' },
    @{ Name = 'Vec::new'; Pattern = 'Vec::new' },
    @{ Name = 'vec!['; Pattern = 'vec!\[' },
    @{ Name = 'Box::new'; Pattern = 'Box::new' },
    @{ Name = 'String::from'; Pattern = 'String::from' },
    @{ Name = '.to_string()'; Pattern = '\.to_string\(\)' }
)

if ($rtFiles.Count -eq 0) {
    Write-Fail 'no .rs file carries the // @rt-hot-path marker; hot path scan cannot be enforced'
}
else {
    foreach ($file in $rtFiles) {
        $lines = @(Get-Content -LiteralPath $file.FullName -ErrorAction SilentlyContinue)
        $testStart = $lines.Count
        for ($i = 0; $i -lt $lines.Count; $i++) {
            if ($lines[$i] -match '#\s*\[cfg\(\s*test\s*\)\]') {
                $testStart = $i
                break
            }
        }
        $hits = 0
        for ($i = 0; $i -lt $testStart; $i++) {
            $line = $lines[$i]
            foreach ($rule in $forbidden) {
                if ($line -match $rule.Pattern) {
                    Write-Fail ("rt-hot-path violation: " + $file.FullName + ":" + ($i + 1) + " -> " + $rule.Name + " | " + $line.Trim())
                    $hits = $hits + 1
                }
            }
        }
        if ($hits -eq 0) {
            Write-Pass ("clean hot path: " + $file.FullName + " (scanned lines 1-" + $testStart + ")")
        }
    }
}

# ---------------------------------------------------------------------------
# Check 5: rustfmt and clippy (-D warnings).
# ---------------------------------------------------------------------------
Write-Section 'Rust formatting and strict clippy'

if (-not (Get-Command cargo -ErrorAction SilentlyContinue)) {
    Write-Fail 'cargo not found on PATH'
}
else {
    Push-Location -LiteralPath $script:GateRoot
    try {
        $fmtExit = Invoke-GateCommand 'cargo fmt --all -- --check' 'cargo' @('fmt', '--all', '--', '--check')
        if ($fmtExit -ne 0) {
            Write-Fail ("cargo fmt --all -- --check failed (exit " + $fmtExit + ")")
        }
        else {
            Write-Pass 'cargo fmt --all -- --check clean'
        }

        $clippyExit = Invoke-GateCommand 'cargo clippy --workspace --all-targets -- -D warnings' 'cargo' @('clippy', '--workspace', '--all-targets', '--', '-D', 'warnings')
        if ($clippyExit -ne 0) {
            Write-Fail ("cargo clippy --workspace --all-targets -- -D warnings failed (exit " + $clippyExit + ")")
        }
        else {
            Write-Pass 'cargo clippy --workspace --all-targets -- -D warnings clean'
        }
    }
    finally {
        Pop-Location
    }
}

# ---------------------------------------------------------------------------
# Check 6: full workspace test suite.
# ---------------------------------------------------------------------------
Write-Section 'Workspace tests'

if (-not (Get-Command cargo -ErrorAction SilentlyContinue)) {
    Write-Fail 'cargo not found on PATH'
}
else {
    Push-Location -LiteralPath $script:GateRoot
    try {
        $testExit = Invoke-GateCommand 'cargo test --workspace' 'cargo' @('test', '--workspace')
        if ($testExit -ne 0) {
            Write-Fail ("cargo test --workspace failed (exit " + $testExit + ")")
        }
        else {
            Write-Pass 'cargo test --workspace clean'
        }
    }
    finally {
        Pop-Location
    }
}

# ---------------------------------------------------------------------------
# Check 7: Wave 2 desktop UI — banned libraries, Radix primitives, no-GPU config.
# Auto-activates once apps/desktop-ui/package.json exists; otherwise [SKIP].
# ---------------------------------------------------------------------------
Write-Section 'Wave 2 desktop UI primitives, banned libraries, and no-GPU config'

$uiRoot = Join-Path $script:GateRoot 'apps/desktop-ui'
$uiPackage = Join-Path $uiRoot 'package.json'

if (-not (Test-Path -LiteralPath $uiPackage -PathType Leaf)) {
    Write-Skip 'Wave 2 UI not initialized yet (apps/desktop-ui/package.json not found)'
}
else {
    $pkg = $null
    try {
        $pkg = Get-Content -LiteralPath $uiPackage -Raw -ErrorAction Stop | ConvertFrom-Json
    }
    catch {
        Write-Fail ("package.json is not valid JSON: " + $_.Exception.Message)
    }

    if ($null -ne $pkg) {
        $declared = @{}
        foreach ($section in @('dependencies', 'devDependencies', 'peerDependencies')) {
            $block = $pkg.$section
            if ($null -ne $block) {
                foreach ($prop in $block.PSObject.Properties) {
                    $declared[$prop.Name] = $true
                }
            }
        }

        $bannedPrefixes = @(
            'antd', '@mui/', '@chakra-ui/', '@mantine/', 'bootstrap', 'daisyui',
            'element-', 'framer-motion', 'gsap', 'lottie-web', 'three', '@react-spring/'
        )
        $bannedHits = 0
        foreach ($name in ($declared.Keys | Sort-Object)) {
            foreach ($prefix in $bannedPrefixes) {
                if ($name -like ($prefix + '*')) {
                    Write-Fail ("banned frontend dependency: " + $name)
                    $bannedHits = $bannedHits + 1
                }
            }
        }
        if ($bannedHits -eq 0) {
            Write-Pass 'no banned frontend library declared'
        }

        $requiredRadix = @(
            '@radix-ui/react-tabs',
            '@radix-ui/react-switch',
            '@radix-ui/react-slider',
            '@radix-ui/react-select',
            '@radix-ui/react-dialog'
        )
        $missing = 0
        foreach ($radix in $requiredRadix) {
            if (-not $declared.ContainsKey($radix)) {
                Write-Fail ("required Radix primitive missing from package.json: " + $radix)
                $missing = $missing + 1
            }
        }
        if ($missing -eq 0) {
            Write-Pass 'all required Radix primitives declared'
        }
    }

    $uiSrc = Join-Path $uiRoot 'src'
    $uiFiles = @()
    if (Test-Path -LiteralPath $uiSrc) {
        $found = Get-ChildItem -LiteralPath $uiSrc -Recurse -File -ErrorAction SilentlyContinue | Where-Object {
            ($_.Extension -eq '.ts') -or ($_.Extension -eq '.tsx')
        }
        if ($null -ne $found) {
            $uiFiles = @($found)
        }
    }

    $uiPatterns = @(
        @{ Name = '<select'; Pattern = '<select' },
        @{ Name = 'type="range"'; Pattern = 'type="range"' },
        @{ Name = 'window.confirm'; Pattern = 'window\.confirm' },
        @{ Name = 'window.alert'; Pattern = 'window\.alert' },
        @{ Name = 'backdrop-blur'; Pattern = 'backdrop-blur' },
        @{ Name = 'backdrop-filter'; Pattern = 'backdrop-filter' },
        @{ Name = 'dark:'; Pattern = 'dark:' }
    )
    $uiHits = 0
    foreach ($file in $uiFiles) {
        $lines = @(Get-Content -LiteralPath $file.FullName -ErrorAction SilentlyContinue)
        for ($i = 0; $i -lt $lines.Count; $i++) {
            foreach ($rule in $uiPatterns) {
                if ($lines[$i] -match $rule.Pattern) {
                    Write-Fail ("UI violation: " + $file.FullName + ":" + ($i + 1) + " -> " + $rule.Name)
                    $uiHits = $uiHits + 1
                }
            }
        }
    }
    if ($uiHits -eq 0) {
        Write-Pass ("no banned UI pattern in " + $uiFiles.Count + " source file(s)")
    }

    $tauriRoot = Join-Path $uiRoot 'src-tauri'
    $gpuConfig = $null
    if (Test-Path -LiteralPath $tauriRoot) {
        $tauriFiles = @(Get-ChildItem -LiteralPath $tauriRoot -Recurse -File -ErrorAction SilentlyContinue | Where-Object {
            @('.json', '.toml', '.rs', '.ts', '.js', '.txt', '.conf') -contains $_.Extension
        })
        foreach ($tf in $tauriFiles) {
            $text = Get-Content -LiteralPath $tf.FullName -Raw -ErrorAction SilentlyContinue
            if (($null -ne $text) -and $text.Contains('--disable-gpu')) {
                $gpuConfig = $tf.FullName
                break
            }
        }
    }
    if ($null -ne $gpuConfig) {
        Write-Pass ("no-GPU WebView2 flag configured: " + $gpuConfig)
    }
    else {
        Write-Fail 'apps/desktop-ui/src-tauri/ does not configure --disable-gpu'
    }
}

# ---------------------------------------------------------------------------
# Verdict.
# ---------------------------------------------------------------------------
Write-Host ''
if ($script:FailureCount -gt 0) {
    Write-Host ("GATE FAILED: " + $script:FailureCount + " violation(s); " + $script:PassCount + " assertion(s) passed.") -ForegroundColor Red
    exit 1
}

Write-Host ("GATE PASSED: " + $script:CheckIndex + "/7 checks green; " + $script:PassCount + " assertion(s) passed.") -ForegroundColor Green
exit 0
