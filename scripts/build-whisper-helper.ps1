$ErrorActionPreference = "Stop"

$WhisperVersion = "v1.9.6"
$WhisperSha256 = "7ab15dc88022d2425ad94dcffd8abbf1b6d7018089b4e48d6b40780738e0b445"
$Url = "https://github.com/ggml-org/whisper.cpp/archive/refs/tags/$WhisperVersion.tar.gz"

$RepoRoot = Resolve-Path (Join-Path $PSScriptRoot "..")
$OutDir = if ($env:FLASH_WHISPER_OUT_DIR) { $env:FLASH_WHISPER_OUT_DIR } else { Join-Path $RepoRoot "core\target\whisper-cpp\$WhisperVersion" }
$OutBin = Join-Path $OutDir "whisper-cli.exe"
$WorkDir = Join-Path $RepoRoot "core\target\whisper-cpp-build-$WhisperVersion"
$Tarball = Join-Path $WorkDir "whisper.cpp-$WhisperVersion.tar.gz"

if (Test-Path $OutBin) {
    Write-Host "build-whisper-helper: cached $OutBin found"
    exit 0
}

if (-not (Get-Command cmake -ErrorAction SilentlyContinue)) {
    throw "build-whisper-helper: cmake is required"
}

New-Item -ItemType Directory -Force -Path $OutDir | Out-Null
New-Item -ItemType Directory -Force -Path $WorkDir | Out-Null

$NeedDownload = $true
if (Test-Path $Tarball) {
    $ExistingHash = (Get-FileHash -Algorithm SHA256 $Tarball).Hash.ToLowerInvariant()
    if ($ExistingHash -eq $WhisperSha256) {
        $NeedDownload = $false
    }
}

if ($NeedDownload) {
    Write-Host "build-whisper-helper: downloading whisper.cpp $WhisperVersion..."
    Invoke-WebRequest -Uri $Url -OutFile $Tarball -UseBasicParsing
    $GotHash = (Get-FileHash -Algorithm SHA256 $Tarball).Hash.ToLowerInvariant()
    if ($GotHash -ne $WhisperSha256) {
        Remove-Item -Force $Tarball -ErrorAction SilentlyContinue
        throw "build-whisper-helper: SHA-256 mismatch (expected $WhisperSha256, got $GotHash)"
    }
}

$SrcDir = Join-Path $WorkDir "src"
$BuildDir = Join-Path $WorkDir "build"
if (Test-Path $SrcDir) { Remove-Item -Recurse -Force $SrcDir }
if (Test-Path $BuildDir) { Remove-Item -Recurse -Force $BuildDir }
New-Item -ItemType Directory -Force -Path $SrcDir | Out-Null
New-Item -ItemType Directory -Force -Path $BuildDir | Out-Null

tar -xzf $Tarball -C $SrcDir --strip-components=1

cmake -S $SrcDir -B $BuildDir `
    -DCMAKE_BUILD_TYPE=Release `
    -DBUILD_SHARED_LIBS=OFF `
    -DGGML_NATIVE=OFF `
    -DGGML_OPENMP=OFF `
    -DWHISPER_BUILD_TESTS=OFF `
    -DWHISPER_BUILD_SERVER=OFF `
    -DWHISPER_BUILD_EXAMPLES=ON

cmake --build $BuildDir --config Release --target whisper-cli --parallel

$BuiltBin = Get-ChildItem -Path $BuildDir -Filter "whisper-cli.exe" -Recurse | Select-Object -First 1
if (-not $BuiltBin) {
    throw "build-whisper-helper: whisper-cli.exe was not produced"
}

Copy-Item -Force $BuiltBin.FullName $OutBin
Remove-Item -Recurse -Force $SrcDir, $BuildDir
Write-Host "build-whisper-helper: built $OutBin"
