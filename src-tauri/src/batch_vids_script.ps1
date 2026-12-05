# =====================================================================
# AkariuMulti - Perangkat Lunak Proprietary / Proprietary Software
# (c) 2026 AkariuMulti (akariu.my.id). Seluruh hak cipta dilindungi.
#
# Berkas ini adalah bagian dari AkariuMulti, perangkat lunak
# komersial berlisensi. Dilarang menyalin, membongkar (reverse
# engineer), memodifikasi, atau mendistribusikan berkas ini di luar
# penggunaan aplikasi AkariuMulti berlisensi. Pelanggaran dapat
# dikenai sanksi sesuai hukum hak cipta yang berlaku.
#
# This file is part of AkariuMulti, licensed commercial software.
# Copying, reverse engineering, modifying, or distributing this file
# outside a licensed AkariuMulti installation is prohibited.
# =====================================================================
<#
.SYNOPSIS
  Kirim batch job vids_clip (Google Vids) ke AkariuMulti (API 127.0.0.1:8765).
  1 folder = 1 klip Vids = 1 job (1 prompt + MAKS 3 gambar).

.DESCRIPTION
  Pasangan Kirim-BatchAssets.ps1 untuk mesin Google Vids. Perbedaan
  penting dari Flow:
  - Bahan MAKSIMAL 3 gambar per klip (aturan Vids). Bila folder berisi
    lebih dari 3 gambar, skrip memberi peringatan dan hanya mengirim
    3 pertama menurut urutan nama.
  - Kuota Vids dihitung PER DETIK per hari (akun gratis 60 detik/hari:
    mis. 4 klip x 15 detik), bukan per video. Aplikasi menjaga batas
    jumlah job per akun dari panel DAN membaca sisa detik langsung di
    halaman Vids; job yang durasinya melebihi sisa hari itu berhenti
    dengan error vids_daily_limit sebelum generate.
  - Akun yang dipakai harus akun Google Vids (mesin Bersih/Otomatis
    dengan url Vids/Docs). Job ke akun Flow biasa ditolak
    vids_wrong_account.
  - Hasil tiba di folder hasil panel dengan nama sesuai nama
    folder bahannya (<nama folder>.mp4), agar gampang dicari.
    Bila ekspor normal gagal, driver mencoba menyelamatkan
    klip dari halaman (rescue) dengan nama yang sama.
  - Nama berkas dikirim APA ADANYA (tanpa awalan folder) - proyek Vids
    dibuat baru per job jadi tidak ada tabrakan nama antar-folder.

  CARA PAKAI (dari PowerShell di folder skrip ini):
    .\Kirim-BatchVids.ps1 -TestOnly        # uji dulu: hanya folder pertama
    .\Kirim-BatchVids.ps1                  # semua folder, SATU PER SATU
    .\Kirim-BatchVids.ps1 -PilihFolder "Segmen_01"
    .\Kirim-BatchVids.ps1 -Durasi 15 -Rasio "9:16" -Resolusi "720p"

  Pengiriman SELALU satu per satu menunggu selesai - tidak ada mode
  tumpuk, supaya kuota detik dan batas harian mudah dilacak.

  PRASYARAT sebelum jalan:
  - AkariuMulti berjalan, API aktif, lisensi berbayar.
  - Akun Google Vids sudah ditambahkan (mesin Otomatis/Bersih) dan
    sudah login Google. Login selalu urusan pemilik.
  - Jendela aplikasi TERLIHAT, jangan minimize, layar menyala, mesin
    jangan tidur selama job berjalan.
  - Folder batch sudah disiapkan (lihat -BuatContoh).

.PARAMETER BatchRoot
  Folder induk batch. Default D:\batch-video

.PARAMETER TestOnly
  Hanya kirim folder pertama. Untuk uji pertama.

.PARAMETER MaxJobs
  Batasi jumlah job yang dikirim (0 = semua folder).

.PARAMETER TimeoutMenit
  Batas tunggu per job. Default 15 menit.

.PARAMETER Akun
  Nama akun Vids untuk rotasi bergiliran (opsional). ID diambil dari
  GET /accounts berdasarkan nama. Bila kosong, skrip memakai
  pemilihan otomatis server (account_id "auto": akun Vids bersih yang
  belum kena batas dan paling sedikit dipakai hari itu).

.PARAMETER PilihOtomatis
  Paksa mode otomatis (sama seperti tanpa -Akun).

.PARAMETER PilihFolder
  Proses HANYA subfolder yang disebut (pisahkan koma).

.PARAMETER BuatContoh
  Buat struktur contoh di BatchRoot (video-vids-01\prompt.txt) lalu berhenti.

.PARAMETER Durasi
  Durasi klip dalam detik (3-15). Default 10.

.PARAMETER Rasio
  Rasio aspek: "9:16" (potret) atau "16:9" (lanskap). Default "9:16".

.PARAMETER Resolusi
  "720p" (semua akun) atau "1080p" (hanya akun Google Pro). Default "720p".
#>
param(
  [string]$BatchRoot = "D:\batch-video",
  [switch]$TestOnly,
  [int]$MaxJobs = 0,
  [int]$TimeoutMenit = 15,
  [string[]]$Akun = @(),
  [switch]$PilihOtomatis,
  [string[]]$PilihFolder = @(),
  [switch]$BuatContoh,
  [int]$Durasi = 10,
  [string]$Rasio = "9:16",
  [string]$Resolusi = "720p"
)

$ErrorActionPreference = "Stop"
$ApiBase = "http://127.0.0.1:8765"

if ($BuatContoh) {
  $contoh = Join-Path $BatchRoot "video-vids-01"
  New-Item -ItemType Directory -Force -Path $contoh | Out-Null
  $promptContoh = "Video produk vertikal: model memperagakan produk dari gambar bahan, studio terang, kamera perlahan mendekat, suasana ceria."
  Set-Content -Path (Join-Path $contoh "prompt.txt") -Value $promptContoh -Encoding UTF8
  Write-Host "Contoh dibuat: $contoh"
  Write-Host "Isi folder itu dengan MAKS 3 gambar bernama 01-....jpg, 02-....jpg, 03-....jpg, lalu jalankan: .\Kirim-BatchVids.ps1 -TestOnly"
  exit 0
}

# --- Token & akun (ID diambil dari server, bukan hardcode) ---
$tokenPath = Join-Path $env:LOCALAPPDATA "com.akariumulti.desktop\api-token.txt"
if (-not (Test-Path $tokenPath)) { throw "Token API tidak ketemu: $tokenPath. Pastikan AkariuMulti sudah berjalan." }
$headers = @{ Authorization = "Bearer $((Get-Content $tokenPath -Raw).Trim())" }

$accounts = (Invoke-RestMethod -Uri "$ApiBase/accounts" -Headers $headers).accounts
$akunId = @{}
$modeAuto = $PilihOtomatis -or $Akun.Count -eq 0
if ($modeAuto) {
  $Akun = @("AUTO")
  Write-Host "Mode otomatis: akun Vids dipilih server per job (account_id=auto)."
} else {
  foreach ($nama in $Akun) {
    $ketemu = $accounts | Where-Object { $_.name -eq $nama } | Select-Object -First 1
    if (-not $ketemu) { throw "Akun '$nama' tidak ada di GET /accounts. Akun yang ada: $(($accounts.name) -join ', ')" }
    $akunId[$nama] = $ketemu.id
  }
  Write-Host "Akun rotasi: $(($Akun | ForEach-Object { "$_ ($($akunId[$_].Substring(0,8))...)" }) -join ', ')"
}
Write-Host "Setelan klip: durasi $Durasi dtk, rasio $Rasio, resolusi $Resolusi. Ingat: kuota Vids per detik (akun gratis 60 dtk/hari)."

# --- Kumpulkan folder video ---
if (-not (Test-Path $BatchRoot)) { throw "Folder batch tidak ada: $BatchRoot (pakai -BuatContoh untuk contoh)" }
$folders = Get-ChildItem -Path $BatchRoot -Directory | Sort-Object Name
if ($PilihFolder -and $PilihFolder.Count -gt 0) {
  $tersedia = $folders.Name
  $tidakAda = $PilihFolder | Where-Object { $_ -notin $tersedia }
  if ($tidakAda) { Write-Host "PERINGATAN: folder tidak ada di ${BatchRoot}: $($tidakAda -join ', ')" -ForegroundColor Yellow }
  $folders = @($folders | Where-Object { $_.Name -in $PilihFolder })
  if ($folders.Count -eq 0) { throw "Tidak ada folder pilihan yang cocok. Folder tersedia: $($tersedia -join ', ')" }
  Write-Host "Mode PilihFolder: hanya memproses $($folders.Count) folder pilihan."
}
if ($TestOnly) { $folders = $folders | Select-Object -First 1 }
if ($MaxJobs -gt 0) { $folders = $folders | Select-Object -First $MaxJobs }
if (-not $folders) { throw "Tidak ada folder video di $BatchRoot" }
Write-Host "Folder ditemukan: $(($folders.Name) -join ', ')"

function Kirim-SatuJob {
  param($Folder, $AccountName)
  # Berkas prompt: utamakan prompt.txt persis; bila tidak ada, terima
  # prompt*.txt / *_prompt.txt / satu-satunya .txt di folder (pola sama
  # seperti Kirim-BatchAssets.ps1).
  $promptPath = Join-Path $Folder.FullName "prompt.txt"
  if (-not (Test-Path $promptPath)) {
    $txts = @(Get-ChildItem -Path $Folder.FullName -File | Where-Object { $_.Extension -eq ".txt" })
    $kandidat = @($txts | Where-Object { $_.Name -like "prompt*" -or $_.Name -like "*_prompt.txt" })
    if ($kandidat.Count -eq 0 -and $txts.Count -eq 1) { $kandidat = $txts }
    if ($kandidat.Count -eq 1) {
      $promptPath = $kandidat[0].FullName
      Write-Host "Prompt $($Folder.Name): memakai $($kandidat[0].Name)"
    } else {
      Write-Host "LEWATI $($Folder.Name): tidak ada prompt.txt dan kandidat berkas prompt tidak tunggal ($($txts.Name -join ', '))" -ForegroundColor Yellow; return $null
    }
  }
  $prompt = (Get-Content $promptPath -Raw).Trim()
  if (-not $prompt) { Write-Host "LEWATI $($Folder.Name): berkas prompt kosong" -ForegroundColor Yellow; return $null }

  $gambar = Get-ChildItem -Path $Folder.FullName -File |
    Where-Object { $_.Extension -match '^\.(jpg|jpeg|png|webp)$' } |
    Sort-Object Name
  if ($gambar.Count -eq 0) { Write-Host "LEWATI $($Folder.Name): tidak ada gambar" -ForegroundColor Yellow; return $null }
  if ($gambar.Count -gt 3) {
    Write-Host "PERINGATAN $($Folder.Name): ada $($gambar.Count) gambar, Vids hanya menerima 3 - hanya 3 pertama yang dikirim: $(($gambar | Select-Object -First 3).Name -join ', ')" -ForegroundColor Yellow
    $gambar = $gambar | Select-Object -First 3
  }

  # Nama berkas dikirim apa adanya (proyek Vids baru per job).
  $files = @()
  foreach ($g in $gambar) {
    $files += @{ name = $g.Name; data_base64 = [Convert]::ToBase64String([IO.File]::ReadAllBytes($g.FullName)) }
  }
  Write-Host "[$($Folder.Name)] $($gambar.Count) gambar -> $AccountName : $(($gambar.Name) -join ', ')"

  $job = @{
    account_id   = $(if ($AccountName -eq 'AUTO') { 'auto' } else { $akunId[$AccountName] })
    mode         = "vids_clip"
    prompt       = $prompt
    duration     = $Durasi
    aspect_ratio = $Rasio
    resolution   = $Resolusi
    result_name  = $Folder.Name
    files        = $files
  }
  $body = $job | ConvertTo-Json -Depth 5
  # WAJIB byte UTF-8 (PowerShell 5.1 mengirim body string sebagai ANSI).
  $res = Invoke-RestMethod -Uri "$ApiBase/jobs" -Method Post -Headers $headers -Body ([System.Text.Encoding]::UTF8.GetBytes($body)) -ContentType "application/json; charset=utf-8"
  Write-Host "  -> job_id $($res.job_id) status $($res.status)"
  return $res.job_id
}

function Tunggu-Job {
  param($JobId, $NamaHasil)
  $batas = (Get-Date).AddMinutes($TimeoutMenit)
  while ((Get-Date) -lt $batas) {
    Start-Sleep -Seconds 20
    $s = Invoke-RestMethod -Uri "$ApiBase/jobs/$JobId" -Headers $headers
    Write-Host "  [$JobId] $($s.status) / $($s.stage)"
    if ($s.status -eq 'done') {
      Write-Host "  SELESAI: $JobId - hasil: $NamaHasil.mp4 di folder hasil" -ForegroundColor Green
      return 'done'
    }
    if ($s.status -in @('failed','cancelled')) {
      Write-Host "  GAGAL: $JobId - $($s.error)" -ForegroundColor Red
      if ($s.error -eq 'vids_export_failed') {
        Write-Host "  Catatan: klipnya SEBENARNYA sudah jadi dan masih ada di proyek Vids akun itu - unduh manual dari proyek itu DI SESI YANG SAMA, tanpa menutup/membuka ulang akun (bila akun sudah dibuka ulang, ekspor kemungkinan besar error lagi). Jangan kirim ulang (kuota detik sudah terpakai)." -ForegroundColor Yellow
      }
      return $s.status
    }
  }
  Write-Host "  TIMEOUT $TimeoutMenit menit: $JobId (cek manual GET /jobs/$JobId)" -ForegroundColor Yellow
  return 'timeout'
}

$idx = 0
$hasil = @()
foreach ($f in $folders) {
  $namaAkun = $Akun[$idx % $Akun.Count]
  $id = Kirim-SatuJob -Folder $f -AccountName $namaAkun
  if ($id) {
    $hasil += [pscustomobject]@{ Folder = $f.Name; Akun = $namaAkun; JobId = $id }
    $statusAkhir = Tunggu-Job -JobId $id -NamaHasil $f.Name
    if ($statusAkhir -eq 'failed') { Write-Host "Job $($f.Name) gagal - lanjut ke folder berikutnya." -ForegroundColor Yellow }
  }
  $idx++
}

Write-Host ""
Write-Host "RINGKASAN:"
$hasil | Format-Table -AutoSize
Write-Host "Semua job sudah ditunggu sampai selesai/gagal. Periksa folder hasil untuk berkas <nama folder>.mp4 dan file log akariu-log-<jobid>.txt."
