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
  Kirim batch job assets_to_video ke AkariuMulti (API 127.0.0.1:8765).
  1 folder = 1 video = 1 job (1 prompt + N gambar, urutan = nomor referensi).

.DESCRIPTION
  Dibuat 2026-11-26 untuk pertanyaan user: "1 prompt 4 gambar, kalau 10 prompt
  video 40 gambar bagaimana menghandle-nya" - jawabannya pola folder per video
  (lihat batch-assets-format.md di folder yang sama).

  CARA PAKAI (jalankan dari PowerShell di PC/VPS, SATU perintah utuh - jangan
  tempel baris per baris seperti job manual; file .ps1 ini justru menghindari
  masalah tempel multi-baris yang dulu membuat job duplikat):
    .\Kirim-BatchAssets.ps1 -TestOnly        # uji dulu: hanya video-01 (4 gambar)
    .\Kirim-BatchAssets.ps1                  # semua folder, SATU PER SATU (aman)
    .\Kirim-BatchAssets.ps1 -KirimSemua      # kirim semua sekaligus TANPA menunggu
                                             # (BELUM TERUJI - lihat peringatan di bawah)

  Urutan pengiriman default = AMAN (satu per satu, tunggu done/failed dulu):
  pola inilah yang terbukti di uji produksi 2026-11-26 (6/6 done). Mode
  -KirimSemua menumpuk job di antrean - risikonya BELUM teruji: worker membuka
  akun job berikutnya beberapa detik sesudah job sebelumnya disuntik, padahal
  skrip job sebelumnya masih generate di WebView yang jadi tersembunyi.
  Pakai -KirimSemua hanya sesudah uji gelombang 3 job ditumpuk lulus.

  URUTAN REFERENSI (jawaban pertanyaan user 2026-11-26 00:26 UTC):
  file diurutkan berdasarkan NAMA (01-, 02-, 03-, 04-) sebelum dikirim, daftar
  itu diteruskan apa adanya lewat POST /jobs { files: [{name, data_base64}] },
  server menyimpannya urut (api_server.rs: files.push berurutan), dan
  flow_script.js v2.8 menempelkannya satu per satu dalam urutan itu lewat
  uploadViaPicker (loop fileDatas berurutan, klik "Tambahkan ke perintah"
  sekali di akhir). Jadi file pertama = "referensi image 1" di prompt.
  CATATAN JUJUR: rantai ini benar berdasarkan konstruksi kode, tapi belum
  pernah dibuktikan live dengan >1 gambar - uji -TestOnly 4 gambar itulah
  pembuktiannya. Pakai prompt yang memberi peran BERBEDA untuk referensi 1
  dan 2, supaya dari videonya langsung kelihatan urutannya benar atau tertukar.

  PRASYARAT sebelum jalan:
  - AkariuMulti berjalan, API aktif, akun Flow sudah login dan berstatus Ready.
  - Jendela aplikasi TERLIHAT, jangan minimize, layar menyala, mesin jangan tidur.
  - Folder batch sudah disiapkan (lihat batch-assets-format.md).

.PARAMETER BatchRoot
  Folder induk batch. Default D:\batch-video

.PARAMETER Mode
  Mode job. Default assets_to_video.

.PARAMETER TestOnly
  Hanya kirim folder pertama (video-01). Untuk uji 4-gambar pertama.

.PARAMETER MaxJobs
  Batasi jumlah job yang dikirim (0 = semua folder).

.PARAMETER KirimSemua
  Kirim semua job sekaligus tanpa menunggu selesai (BELUM TERUJI, lihat atas).

.PARAMETER TimeoutMenit
  Batas tunggu per job dalam mode tunggu. Default 30 menit.

.PARAMETER Akun
  Nama akun untuk rotasi bergiliran (opsional). ID akun diambil dari
  GET /accounts berdasarkan nama - bukan hardcode. Bila -Akun tidak
  diisi, skrip memakai pemilihan akun otomatis server (account_id
  "auto", berdasar kesiapan + sisa kredit) - sama seperti -PilihOtomatis.

.PARAMETER PilihOtomatis
  Abaikan rotasi -Akun: tiap job dikirim dengan account_id "auto" dan
  server memilihkan akun Flow saat giliran job jalan, berdasar kesiapan
  (tidak terkarantina, pemanasan Ready, kuota harian belum penuh) dan
  sisa kredit tercatat (yang cukup dan terbesar didahulukan). Butuh
  aplikasi build 2026-11-28 malam atau lebih baru.

.PARAMETER PilihFolder
  Proses HANYA subfolder yang disebut (satu atau beberapa nama,
  pisahkan dengan koma). Contoh: -PilihFolder "Segmen_05","Segmen_07".
  Nama yang tidak ditemukan diberi peringatan; bila tidak ada yang
  cocok, skrip berhenti dan menampilkan daftar folder tersedia.

.PARAMETER BuatContoh
  Buat struktur contoh di BatchRoot (video-01\prompt.txt template) lalu berhenti.
  Gambar tetap harus diisi sendiri.
#>
param(
  [string]$BatchRoot = "D:\batch-video",
  [string]$Mode = "assets_to_video",
  [switch]$TestOnly,
  [int]$MaxJobs = 0,
  [switch]$KirimSemua,
  [int]$TimeoutMenit = 30,
  [string[]]$Akun = @(),
  [switch]$PilihOtomatis,
  [string[]]$PilihFolder = @(),
  [switch]$BuatContoh,
  [string]$Model = "",
  [string]$AspectRatio = "",
  [string]$Resolution = "",
  [int]$Duration = 0,
  [int]$Count = 0
)

$ErrorActionPreference = "Stop"
$ApiBase = "http://127.0.0.1:8765"

if ($BuatContoh) {
  $contoh = Join-Path $BatchRoot "video-01"
  New-Item -ItemType Directory -Force -Path $contoh | Out-Null
  $promptContoh = "Video produk: referensi image 1 adalah produk utama di tengah meja, referensi image 2 adalah kemasan di sampingnya, referensi image 3 latar belakang dapur, referensi image 4 tangan memegang produk. Kamera perlahan mendekat ke produk."
  Set-Content -Path (Join-Path $contoh "prompt.txt") -Value $promptContoh -Encoding UTF8
  Write-Host "Contoh dibuat: $contoh"
  Write-Host "Isi folder itu dengan gambar bernama 01-....jpg, 02-....jpg, 03-....jpg, 04-....jpg, lalu jalankan: .\Kirim-BatchAssets.ps1 -TestOnly"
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
  Write-Host "Mode otomatis: akun dipilih server per job (account_id=auto) berdasar kesiapan + sisa kredit."
  try {
    $kredit = (Invoke-RestMethod -Uri "$ApiBase/credits" -Headers $headers).credits
    foreach ($c in $kredit) {
      $namaK = ($accounts | Where-Object { $_.id -eq $c.account_id } | Select-Object -First 1).name
      Write-Host "  Kredit $namaK`: sisa $($c.remaining), biaya terakhir $($c.last_cost), refresh $($c.refresh)"
    }
  } catch { Write-Host "Info: tidak bisa membaca GET /credits ($_)" }
} else {
  foreach ($nama in $Akun) {
    $ketemu = $accounts | Where-Object { $_.name -eq $nama } | Select-Object -First 1
    if (-not $ketemu) { throw "Akun '$nama' tidak ada di GET /accounts. Akun yang ada: $(($accounts.name) -join ', ')" }
    $akunId[$nama] = $ketemu.id
  }
  Write-Host "Akun rotasi: $(($Akun | ForEach-Object { "$_ ($($akunId[$_].Substring(0,8))...)" }) -join ', ')"
}

# --- Hitung pemakaian hari ini (info saja; batas 10/hari ditegakkan worker) ---
try {
  $awalHariUnix = [int64]([datetimeoffset](Get-Date).Date).ToUnixTimeSeconds()
  $semuaJob = (Invoke-RestMethod -Uri "$ApiBase/jobs" -Headers $headers).jobs
  foreach ($nama in $Akun) {
    if ($modeAuto) { break }
    $pakai = ($semuaJob | Where-Object { $_.account_id -eq $akunId[$nama] -and $_.created_at -ge $awalHariUnix }).Count
    Write-Host "Pemakaian hari ini $nama`: $pakai / 10"
  }
} catch { Write-Host "Info: tidak bisa membaca GET /jobs ($_)" }

# --- Kumpulkan folder video ---
if (-not (Test-Path $BatchRoot)) { throw "Folder batch tidak ada: $BatchRoot (pakai -BuatContoh untuk contoh, atau buat folder video-01 dst.)" }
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
  # Berkas prompt: utamakan prompt.txt persis. Bila tidak ada, terima
  # berkas prompt*.txt atau *_prompt.txt (nama mengikuti tool pembuat
  # materi user, mis. prompt_<proyek>_S01.txt), atau satu-satunya berkas
  # .txt di folder. Kandidat lebih dari satu tanpa prompt.txt = ambigu.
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

  # URUTAN = urutan nama file. Pakai awalan 2 digit (01-, 02-, ...) supaya
  # sort leksikal = sort numerik (maks 99 gambar per video).
  $gambar = Get-ChildItem -Path $Folder.FullName -File |
    Where-Object { $_.Extension -match '^\.(jpg|jpeg|png|webp)$' } |
    Sort-Object Name
  if ($gambar.Count -eq 0) { Write-Host "LEWATI $($Folder.Name): tidak ada gambar" -ForegroundColor Yellow; return $null }

  $refCount = ([regex]::Matches($prompt, 'referensi image')).Count
  if ($refCount -gt 0 -and $refCount -ne $gambar.Count) {
    Write-Host "PERINGATAN $($Folder.Name): prompt menyebut 'referensi image' $refCount kali tapi ada $($gambar.Count) gambar - periksa nomornya!" -ForegroundColor Yellow
  }

  # Nama aset di Flow = "<folder>--<nama file>" supaya unik per folder.
  # Tool user menghasilkan nama generik yang sama di tiap segmen
  # (01_frame-awal.png, 02_model-sari.png, ...) dengan ISI BERBEDA;
  # tanpa awalan folder, picker Flow akan memakai ulang aset segmen
  # lain yang namanya kebetulan sama (jebakan nama-sama-isi-beda).
  # File lokal TIDAK diubah; hanya nama di payload job yang dikirim.
  $files = @()
  foreach ($g in $gambar) {
    $files += @{ name = "$($Folder.Name)--$($g.Name)"; data_base64 = [Convert]::ToBase64String([IO.File]::ReadAllBytes($g.FullName)) }
  }
  Write-Host "[$($Folder.Name)] $($gambar.Count) gambar -> $AccountName : $(($gambar.Name) -join ', ')"

  $job = @{
    account_id = $(if ($AccountName -eq 'AUTO') { 'auto' } else { $akunId[$AccountName] })
    mode       = $Mode
    prompt     = $prompt
    files      = $files
    result_name = $Folder.Name
  }
  if ($Model)       { $job.model = $Model }
  if ($AspectRatio) { $job.aspect_ratio = $AspectRatio }
  if ($Resolution)  { $job.resolution = $Resolution }
  if ($Duration)    { $job.duration = $Duration }
  if ($Count)       { $job.count = $Count }
  # Kosong = ikuti default panel Otomasi AI (Tahap 5 2b-1). Jangan isi Model
  # di sini kecuali mau menimpa - default panel saat ini masih Omni 1.1 Flash
  # (dihentikan 5 Des); ganti dulu ke Omni 1.2 Flash sesudah job bukti lolos.

  $body = $job | ConvertTo-Json -Depth 5
  # WAJIB byte UTF-8: body string PowerShell 5.1 dikirim sebagai ANSI,
  # dan prompt dari tool user memuat karakter non-ASCII (mis. em-dash)
  # yang membuat server gagal membaca body sebagai UTF-8 lalu menjawab
  # invalid_json (terbukti 2026-11-26 pada batch segmen pertama).
  $res = Invoke-RestMethod -Uri "$ApiBase/jobs" -Method Post -Headers $headers -Body ([System.Text.Encoding]::UTF8.GetBytes($body)) -ContentType "application/json; charset=utf-8"
  Write-Host "  -> job_id $($res.job_id) status $($res.status)"
  return $res.job_id
}

function Tunggu-Job {
  param($JobId)
  $batas = (Get-Date).AddMinutes($TimeoutMenit)
  while ((Get-Date) -lt $batas) {
    Start-Sleep -Seconds 30
    $s = Invoke-RestMethod -Uri "$ApiBase/jobs/$JobId" -Headers $headers
    Write-Host "  [$JobId] $($s.status) / $($s.stage)"
    if ($s.status -eq 'done')    { Write-Host "  SELESAI: $JobId" -ForegroundColor Green; return 'done' }
    if ($s.status -in @('failed','cancelled')) {
      Write-Host "  GAGAL: $JobId - $($s.error)" -ForegroundColor Red; return $s.status
    }
    # status 'queued' berlama-lama = jeda acak per akun (3-8 menit), normal. Jangan kirim ulang.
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
    if (-not $KirimSemua) {
      $statusAkhir = Tunggu-Job -JobId $id
      if ($statusAkhir -eq 'failed') { Write-Host "Job $($f.Name) gagal - lanjut ke folder berikutnya." -ForegroundColor Yellow }
    }
  }
  $idx++
}

Write-Host ""
Write-Host "RINGKASAN:"
$hasil | Format-Table -AutoSize
if ($KirimSemua) {
  Write-Host "Mode KirimSemua: job ditumpuk tanpa menunggu. Pantau GET /jobs sampai semua done, lalu periksa folder hasil."
} else {
  Write-Host "Semua job sudah ditunggu sampai selesai/gagal. Periksa folder hasil untuk file videonya."
}
Write-Host "Catatan uji 4-gambar: skrip v2.8 hanya memverifikasi ADA gambar tertempel di komposer, bukan JUMLAHNYA (4). Periksa videonya: apakah keempat referensi tampil sesuai peran di prompt - itu bukti urutannya benar."
