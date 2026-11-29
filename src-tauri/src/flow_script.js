// =====================================================================
// AkariuMulti - Perangkat Lunak Proprietary / Proprietary Software
// (c) 2026 AkariuMulti (akariu.my.id). Seluruh hak cipta dilindungi.
//
// Berkas ini adalah bagian dari AkariuMulti, perangkat lunak
// komersial berlisensi. Dilarang menyalin, membongkar (reverse
// engineer), memodifikasi, atau mendistribusikan berkas ini di luar
// penggunaan aplikasi AkariuMulti berlisensi. Pelanggaran dapat
// dikenai sanksi sesuai hukum hak cipta yang berlaku.
//
// This file is part of AkariuMulti, licensed commercial software.
// Copying, reverse engineering, modifying, or distributing this file
// outside a licensed AkariuMulti installation is prohibited.
// =====================================================================
// flow_script.js — Skrip otomasi Google Flow untuk AkariuMulti.
// Sejak Tahap 5 file ini DITANAM di binary aplikasi (src-tauri/src/
// flow_script.js, dibaca jobs.rs lewat include_str!) — user tidak
// perlu menyalin apa pun. Salinan di AppLocalData tetap didukung
// sebagai timpaan darurat: bila ada dan tidak kosong, itu yang
// dipakai. Worker jobs.rs menyuntikkan window.__akariuJob lalu isi
// file ini.
// Parameter job: { id, mode, model, aspect_ratio, prompt, files_data: [{name, base64}] }
// v2.27 (2026-11-29): KLIK PICKER BISA LANGSUNG MENEMPELKAN ASET.
// Job c655b689 (Lonadalja69, berkas folder Canvas baru) gagal di
// selectAndAdd: klik percobaan 1 tidak mengaktifkan tombol
// Tambahkan, lalu elemen hilang dari picker. Job UJI sesudahnya
// membuktikan klik itu sebenarnya MENEMPELKAN berkas ke-1 ke
// komposer (gerbang komposer menemukan 1 chip tertinggal) - klik
// pada opsi picker bisa langsung menempelkan aset tanpa lewat
// tombol Tambahkan, sesuai pengamatan user 2026-11-29 pagi.
// Perbaikan: (1) selectAndAdd menerima pemeriksa chip - bila
// jumlah chip komposer bertambah sesudah klik, itu keberhasilan;
// verifikasi identitas src oleh pemanggil tetap menjaga bila
// yang menempel aset tetangga. (2) Percobaan ulang selectAndAdd
// memasang ulang saringan Telusuri aset sebelum mencari elemen
// (daftar bisa ter-render ulang dan saringan tereset sesudah
// klik). (3) Jalur sesudah-upload memakai getter src-dulu seperti
// jalur cadangan, plus jeda stabilisasi sesudah aset ditemukan.
// v2.26 (2026-11-29): perbaikan arah peta nama di composerMatchesJob
// (assetSrcByName memetakan nama -> src; v2.25 menulisnya terbalik
// sehingga baris susunan komposer pada jalur cocok tampil src
// mentah - fungsi cocoknya sendiri tidak terpengaruh, terbukti
// lulus uji v2.25 di Gisanvutin).
// v2.25 (2026-11-29): IDENTITAS CHIP DIBACA DARI GALERI PROYEK.
// Cara v2.24 (cocokkan src chip dengan hasil Telusuri aset) gugur
// di uji A': aset yang sedang terpasang di komposer TIDAK muncul
// di pencarian picker editor itu. Probe-chip membuktikan chip
// tidak membawa nama berkas (alt generik "Gambar bahan"); tetapi
// probe-galeri membuktikan kartu galeri proyek yang berjudul nama
// berkas memakai blob-id src yang SAMA PERSIS dengan chip-nya
// (4/4 cocok berurutan). composerMatchesJob kini memetakan
// blob-id -> judul kartu galeri, lalu membandingkan nama per
// posisi chip - tanpa membuka picker sama sekali.
// v2.24 (2026-11-29): CEK KOMPOSER SEBELUM MENEMPEL. Batch produksi
// pagi 2026-11-29 membuktikan peringatan komposer kotor tidak cukup:
// skrip menumpuk bahan di atas chip sisa uji - 1 job gagal di tengah
// (Mojisusty), 1 job gagal upload (Gisanvutin). Kini untuk mode
// non-frame: komposer tidak kosong -> periksa per posisi lewat src
// Telusuri aset; isinya PERSIS bahan job ini dengan urutan sama ->
// tempel dilewati, langsung prompt/generate; selain itu job BERHENTI
// sebelum generate dengan error jelas. Job tanpa bahan (teks) yang
// menemukan chip di komposer juga berhenti - chip asing tidak boleh
// ikut menjadi referensi diam-diam.
// v2.23 (2026-11-29): LOGGING RUTE PEMILIHAN (isi tempel tidak
// berubah dari v2.22). Uji Mojisusty benar di layar, tetapi log
// tidak bisa membuktikan rute mana yang berjalan karena tangkapan
// src identitas tetap kosong di jalur upload. Kini: jalur upload
// mencatat 'dipilih lewat Telusuri aset' atau peringatan cadangan,
// dan setiap berkas yang lolos tanpa pemeriksaan identitas mencatat
// baris eksplisit 'pemeriksaan identitas dilewati'.
// v2.22 (2026-11-29): PILIH HASIL UPLOAD JUGA DARI DAFTAR TERSARING.
// Uji upload bersih di Lonadalja69 membuktikan log bisa tampak
// sempurna sementara layar salah: keempat upload tercatat muncul
// dengan nama benar dan hitungan chip pas, tetapi chip pertama
// gambar galeri dan berkas ke-4 tidak masuk (tertukar satu langkah).
// Sebabnya: memilih dari daftar penuh yang sedang bergejolak sesudah
// upload - simpul DOM picker dipakai ulang saat daftar ter-render
// ulang, klik mendarat pada aset tetangga; teks+hitungan tidak bisa
// melihatnya, dan tangkapan src untuk verifikasi identitas pulang
// kosong di kondisi bergejolak itu. Obatnya: sesudah upload selesai,
// pemilihan dilakukan dari daftar tersaring Telusuri aset (persis
// jalur pakai ulang v2.21 yang terbukti) - semua kandidat di sana
// berkas yang sama, dan src identitas tertangkap dari elemen stabil.
// v2.21 (2026-11-29): CARI DULU DI TELUSURI ASET (usul user). Per
// berkas, skrip kini mengetik nama payload lengkap di kolom pencarian
// picker (input aria-label "Telusuri aset", terpetakan live lewat
// probe-telusuri2: nama persis menyaring daftar ke aset itu saja,
// nama ngawur = 0 opsi, bersihkan = daftar pulih). Ketemu -> pakai
// ulang TANPA upload; saringan kosong -> upload (jalur v2.20 di
// daftar penuh sesudah pencarian dibersihkan). Di proyek ramai ini
// menutup sisa celah salah-sambar: daftar tersaring tidak memuat
// aset tetangga sama sekali. Plus peringatan di log bila komposer
// tidak kosong saat job mulai (sisa chip job/uji sebelumnya).
// v2.20 (2026-11-29): VERIFIKASI IDENTITAS TEMPEL. Aset hasil upload
// kini dikenali dari SRC gambarnya (src baru dibanding potret picker
// sebelum upload), BUKAN dari teks nama/teks baru - jalan pintas teks
// terbukti menyambar aset galeri tetangga di proyek ramai (kasus
// Ijanzahan 2026-11-29: urutan komposer 3-1-2-3, tiap chip bergeser
// satu berkas). Sesudah tiap berkas tertempel, src chip baru WAJIB
// sama dengan src aset yang dipilih untuk berkas itu; tidak cocok =
// job berhenti sebelum generate (tanpa bakar kredit). Pilihan di
// picker juga dicari ulang berdasar src (identitas), nama cadangan.
// v2.19 (2026-11-28): SAKLAR LOG JOB. Bila setelan panel save_job_log
// MATI (J.save_job_log === false), saveLog() tidak mengunduh file
// akariu-log ke folder hasil (permintaan user: folder hasil bersih;
// konsekuensinya job tanpa log tidak bisa ditelusuri). Bawaan aktif.
// v2.18 (2026-11-28): SINYAL SELESAI + UNDUH OTOMATIS OPSIONAL.
// Di semua jalan keluar run() skrip kini melaporkan tuntas lewat
// POST /accounts/{id}/report-complete {job_id, ok} — worker pada mode
// tunggu tuntas (setelan panel wait_for_completion, bawaan aktif)
// menunggu sinyal ini sebelum membuka akun/job berikutnya, karena
// unduhan WebView latar tersendat (uji sebaran 5 gambar 2026-11-28:
// unduhan tertahan sampai akun dibuka manual). Bila setelan panel
// auto_download MATI (J.auto_download === false), fase unduh dilewati:
// skrip menunggu sinyal persen selesai saja, hasil dibiarkan di
// galeri untuk diunduh manual, lalu tetap membaca ulang saldo.
// v2.17 (2026-11-28): BACA KREDIT FLOW (pemetaan live 2026-11-28,
// probe dump-kredit 1-4 di Gisanvutin). Sesudah setelan job terpasang,
// biaya dibaca dari elemen flow-credit-cost-label ("Pembuatan akan
// menggunakan N kredit") dan saldo dari panel akun (klik avatar
// "Detail akun" -> FLOW-ACCOUNT-PANEL -> "N kredit Google Flow" +
// jam refresh). Keduanya dilaporkan ke API lewat POST
// /accounts/{id}/report-credits. Biaya > saldo = job berhenti SEBELUM
// generate dengan error insufficient_credits (kredit tidak terbuang).
// Saldo dibaca ulang sesudah unduhan selesai agar catatan panel segar.
// Membaca label langsung (bukan tabel tarif) membuat akun Pro (durasi
// s.d. 15 dtk, tarif beda) ikut terbaca apa adanya.
// v2.16 (2026-11-27): BANNER HANYA MODE DEBUG. TERBUKTI LIVE
// 2026-11-27: banner sisa job lama terhapus saat job mulai, tanpa
// banner selama job berjalan, rantai generate sampai unduh utuh.
// Banner besar di atas halaman Flow adalah jejak paling kasar di halaman
// (teks peringatan Flow sendiri menyebut "ekstensi browser yang mengubah
// halaman"). Produksi kini TANPA banner: semua status tetap tercatat di
// file akariu-log yang diunduh tiap job. Debug: prompt diawali 'DEBUG:'
// (awalan dibuang sebelum prompt diisi, seperti 'OBS:') atau job membawa
// J.debug_banner = true. Semua pemanggilan banner() tidak diubah -
// fungsi banner() sendiri yang diam bila SHOW_BANNER mati.
// v2.13 (2026-11-26): PENARGETAN UNDUH DIPERKETAT dari log batch malam
// yang sama. Job video-01 LULUS penuh (urutan benar, mp4 terunduh),
// tapi job video-02: video tidak pernah muncul di galeri (persen
// hilang, diduga generate gagal di sisi Flow) dan pemburu unduh malah
// menargetkan kartu BAHAN + tombol 'Hapus', karena potret awal membaca
// 0 kartu (virtualisasi) sehingga daftar kecualikan kosong. Kini:
// (1) nama file masukan job + 'Hapus'/'Delete' selalu dikecualikan
// dari target unduh di semua jalur, (2) uji judul-kalimat memakai
// judul sesudah awalan ikon dibuang (kartu hantu 'videocam Video'
// lolos di v2.12 dan membuang 2 percobaan), (3) fallback grid disaring
// dengan pengecualian yang sama, (4) bila 2 menit sesudah fase unduh
// mulai tidak ada kartu hasil sama sekali, skrip berhenti dengan
// error 'hasil tidak muncul' alih-alih memburu kartu lain.
// v2.15 (2026-11-26): MODE UJI UPLOAD - prompt berawalan 'UJIUPLOAD:'
// menghentikan skrip sesudah tempel terverifikasi + log susunan
// komposer, tanpa mengisi prompt dan tanpa generate (tanpa bakar
// kredit). Dipakai untuk uji tempel bertahap di akun/proyek baru.
// v2.14 (2026-11-26): LOG SUSUNAN KOMPOSER - sesudah bahan terverifikasi
// tertempel, skrip mencatat susunan akhir chip bahan di komposer
// (kiri -> kanan, dicocokkan lewat src gambar yang ditangkap saat
// berkas dipilih di picker). Latar: user melihat susunan '04 dulu lalu
// 1 2 3' pada job video-02; pengukuran terkendali di Ijanzahan malam
// yang sama membuktikan susunan chip komposer SAMA PERSIS dengan
// urutan tempel (galeri memang terbalik - terbaru dulu - tapi itu
// bukan penomoran referensi). Log ini membuktikan susunan di tiap job.
// v2.12 (2026-11-26): LANGKAH UNDUH DIAMANKAN — pada uji proyek baru
// malam 2026-11-26, unduhan yang mendarat adalah ZIP PROYEK berisi
// semua media (4 bahan + video) dan tawaran unduh proyek berulang
// terus: pencari item menu "Download" memindai seluruh dokumen dan
// diduga mengenai item unduh level-proyek; submenu resolusi tak
// pernah muncul sehingga kartu tak ditandai terunduh dan loop
// mengulang klik yang sama sampai batas 8 menit. Kini: (1) item menu
// dicari hanya di antara item yang BARU muncul sesudah klik menu
// kartu (potret sebelum/sesudah), (2) item yang mengandung kata
// "proyek"/"project" DILARANG diklik, (3) percobaan unduh per kartu
// maks 2x — sesudah itu, bila belum ada yang terunduh, skrip berhenti
// dengan error jelas (unduh manual) alih-alih berputar 8 menit.
// v2.11 (2026-11-26): SELEKSI PICKER DIVERIFIKASI + KLIK ULANG — pada
// uji ulang v2.10, klik skrip pada berkas ke-4 tidak menyeleksi aset
// (tombol "Tambahkan ke perintah" tidak pernah aktif, timeout 15 dtk),
// padahal klik manual user pada aset yang sama langsung berhasil dan
// Flow TIDAK membatasi bahan di 3 (gambar ke-4 tertempel manual di
// Omni 1.2 mode Bahan). Sebab paling cocok: elemen opsi basi/tertimpa
// render ulang daftar picker sesudah penambahan sebelumnya.
// selectAndAdd kini: cari elemen SEGAR tiap percobaan, scrollIntoView,
// klik, lalu tunggu tombol Tambahkan aktif sebagai bukti seleksi;
// gagal -> ulangi (maks 3x) sebelum menyerah dengan error jelas.
// v2.10 (2026-11-26): SIKLUS TAMBAH PER BERKAS DI PICKER — versi lama
// memilih semua berkas dulu baru sekali klik "Tambahkan ke perintah";
// picker Flow ternyata SELEKSI-TUNGGAL (klik berikutnya menggantikan
// pilihan sebelumnya), jadi pada job multi-gambar hanya gambar
// TERAKHIR yang tertempel (terbukti live pada uji batch pertama:
// 4 gambar terunggah, hanya ke-4 yang masuk komposer, video tetap
// terbuat dari 1 gambar). uploadViaPicker kini: satu siklus penuh
// per berkas (buka picker -> pilih/unggah -> Tambahkan -> verifikasi
// jumlah gambar komposer bertambah 1) dan job berhenti sebelum
// generate bila ada berkas yang tidak tertempel.
// v2.9 (2026-11-26): DURASI SLIDER OMNI 1.2 FLASH — model itu tidak
// punya radio durasi; durasinya slider input[type=range] aria-label
// "Durasi" (Angular Material). Dipetakan live di akun biasa Gisanvutin:
// indeks 0..7 = 3..10 dtk (setter native + event input/change terbukti
// menggerakkan tampilan "N Dtk"). Akun Pro rentangnya 3..15 dtk (info
// user), jadi setDuration TIDAK memakai rumus indeks: ia menggeser
// slider selangkah demi selangkah dan berhenti saat teks tampilan
// sama dengan durasi job (kalibrasi dari tampilan, aman beda kelas
// akun). Model lama (Omni 1.1, Veo) tetap jalur radio seperti biasa.
// v2.8 (2026-11-25): DETEKSI PERINGATAN AKUN — skrip mengawasi teks
// peringatan Flow ("aktivitas yang tidak biasa" / "unusual
// activity") sebelum generate dan selama menunggu hasil; bila
// muncul, skrip melapor ke POST /accounts/{id}/report-warning
// (akun dikarantina di server, job berikutnya ditolak worker)
// lalu berhenti dengan error account_warned.
// v2.7 (2026-11-25): target unduhan DIBATASI sebanyak count job dan
// potret awal menunggu jumlah kartu stabil. Sebab: job count=1 malam
// 2026-11-25 ikut mengunduh gambar manual user yang dibuat tepat
// sebelum job (kartunya belum ter-render saat potret, jadi terbaca
// "judul baru") dan Flow mengirimnya sebagai zip berisi aset proyek.
// v2.6.1 (2026-11-25): banner akhir dibuat jujur — "perintah unduh dikirim,
// periksa folder flow-downloads". Skrip di halaman tidak bisa memastikan
// file mendarat (koreksi user 2026-11-24: file kura-kura tidak mendarat walau
// banner hijau "SELESAI - hasil diunduh" muncul). Lihat juga
// tahap5-mitigasi-pembatasan.md butir 2.
// Mode: text_to_image | image_to_image | text_to_video | frames_to_video | assets_to_video
// v2.1: target unduh dikenali dari JUDUL BARU: potret semua teks tombol
// sebelum generate; sesudah persen selesai, judul hasil adalah teks
// tombol yang belum ada di potret (judul ringkasan Flow selalu baru).
// Menu diambil dari "Opsi lainnya" yang menempel pada judul itu (mundur
// = grup pratinjau, maju = grup grid). v2.0 gagal: judul target terbaca
// sebagai nama ikon ("add", "favorite") dari grup pratinjau.
// v2.0: target unduh diganti ke GRUP PRATINJAU (grup [Favorit][Gunakan]
// [Opsi] pertama di halaman, judulnya tepat sesudah grup) — sesudah
// generate selesai, pratinjau otomatis menampilkan hasil terbaru, dan
// grup ini selalu ter-render. Kartu grid jadi cadangan saja (daftar
// virtualnya terbukti tak bisa diandalkan saat job berjalan: v1.8/v1.9
// menemukan 0 kartu selama menit-menit, lalu kartu lama acak).
// v1.9: sebelum membaca kartu, galeri digulir ke atas dulu — daftarnya
// virtual, kartu terbaru hanya ter-render bila area atas terlihat
// (v1.8 menemukan 0 kartu / kartu lama di posisi gulir yang salah).
// Awalan ikon satu kata ("image ...", "videocam ...") juga dibuang.
// v1.8: deteksi selesai memakai SINYAL PERSEN dari log observasi
// (selama membuat, halaman menampilkan "N%"; persen hilang 2 poll
// berturut-turut = selesai), lalu unduh kartu terbaru. Mode OBSERVASI
// tetap tersedia untuk riset.
// v1.7: klik generate memakai KLIK TERPERCAYA dari aplikasi (CDP WebView2,
// endpoint POST /accounts/{id}/click; token + alamat API disisipkan jobs.rs
// ke window.__akariuJob). Tombol dicari ulang tepat sebelum diklik.
// Bila panggilan API gagal, jatuh ke humanClick biasa.
// v1.6: klik tombol generate diganti rangkaian event penunjuk lengkap
// (pointerdown/mousedown/pointerup/mouseup/click di tengah tombol) — bukti
// live 2026-11-24: .click() polos TIDAK memicu generate di mode Gambar
// (klik manual normal, prompt & tombol semua benar), sedangkan mode Video
// kebetulan menerimanya.
// v1.5: mode OBSERVASI — bila prompt job diawali "OBS:", skrip tetap mengatur
// mode dan mengklik generate, tapi sesudahnya TIDAK mengklik apa pun; ia
// hanya mencatat keadaan mentah halaman tiap 5 detik ke log. Log v1.4
// membuktikan layout halaman BERUBAH TOTAL saat generate (elemen <video>
// 7 -> 1, kartu grid hilang dari DOM), jadi keadaan "sedang membuat" harus
// dipetakan dulu sebelum deteksi selesai bisa dirancang dengan benar.
// Judul kartu kini juga dibuang awalan ikonnya ("play_circle Kucing..." ->
// "Kucing..."). Jeda antar klik dibuat sedikit acak.
(function () {
  var J = window.__akariuJob;
  if (!J || !J.id) return;
  if (window.__akariuStartedFor === J.id) return;
  window.__akariuStartedFor = J.id;

  // v2.16: banner hanya bila mode debug diminta. Produksi = tanpa banner.
  // 'DEBUG:' dibuang dari prompt di sini agar UJIUPLOAD:/OBS: yang
  // mengikutinya tetap dikenali, dan prompt bersih saat diisi ke Flow.
  var SHOW_BANNER = (J.debug_banner === true) || ((J.prompt || '').indexOf('DEBUG:') === 0);
  if ((J.prompt || '').indexOf('DEBUG:') === 0) J.prompt = (J.prompt || '').slice(6).trim();
  // v2.16: mode produksi juga menghapus banner sisa job sebelumnya
  // dari halaman. Elemen #akariu-banner tidak pernah dibersihkan
  // oleh versi lama, jadi tanpa ini halaman membawa jejak banner
  // selamanya (dan terlihat seperti banner masih aktif).
  if (!SHOW_BANNER) {
    var staleBanner = document.getElementById('akariu-banner');
    if (staleBanner) staleBanner.remove();
  }

  function banner(text, ok) {
    if (!SHOW_BANNER) return;
    var d = document.getElementById('akariu-banner');
    if (!d) {
      d = document.createElement('div');
      d.id = 'akariu-banner';
      d.style.cssText = 'position:fixed;top:0;left:0;right:0;z-index:999999;color:white;font-size:20px;text-align:center;padding:10px;font-family:sans-serif;';
      document.body.appendChild(d);
    }
    d.style.background = ok ? 'green' : 'red';
    d.textContent = text;
  }
  var LOG = [];
  function log(msg) {
    LOG.push(new Date().toISOString().slice(11, 19) + ' ' + msg);
  }
  function saveLog() {
    if (J.save_job_log === false) return; // saklar panel: log tidak disimpan
    try {
      var b = new Blob([LOG.join('\n')], { type: 'text/plain' });
      var x = document.createElement('a');
      x.href = URL.createObjectURL(b);
      x.download = 'akariu-log-' + J.id.slice(0, 8) + '.txt';
      document.body.appendChild(x);
      x.click();
    } catch (e) { /* abaikan */ }
  }
  // Deteksi peringatan akun (v2.8): pola teks peringatan Flow yang
  // terbukti muncul 2026-11-24 saat akun Hajanzutis dibatasi.
  var WARN_PATTERNS = ['aktivitas yang tidak biasa', 'unusual activity'];
  function warningSnippet() {
    var t = (document.body && document.body.innerText) || '';
    var low = t.toLowerCase();
    for (var wi = 0; wi < WARN_PATTERNS.length; wi++) {
      var ix = low.indexOf(WARN_PATTERNS[wi]);
      if (ix >= 0) return t.slice(Math.max(0, ix - 30), ix + 90).replace(/\s+/g, ' ').trim();
    }
    return null;
  }
  async function reportWarning(snippet) {
    log('PERINGATAN AKUN terdeteksi: ' + snippet);
    try {
      await fetch(J.api_base + '/accounts/' + J.account_id + '/report-warning', {
        method: 'POST',
        headers: { 'Authorization': 'Bearer ' + J.api_token, 'Content-Type': 'application/json' },
        body: JSON.stringify({ reason: 'account_warned', detail: snippet })
      });
      log('laporan peringatan terkirim ke API - akun dikarantina di server');
    } catch (e) {
      log('gagal melapor peringatan: ' + e.message);
    }
  }
  async function abortIfWarned(where) {
    var snip = warningSnippet();
    if (!snip) return;
    await reportWarning(snip + ' [' + where + ']');
    throw new Error('account_warned: ' + snip);
  }
  // --- Kredit Flow (v2.17) ---
  // Biaya per generate dari label resmi Flow; null bila tidak terbaca.
  function creditCostNow() {
    var el = document.querySelector('flow-credit-cost-label');
    if (!el) return null;
    var m = /(\d+)\s*kredit/i.exec((el.textContent || '').replace(/\s+/g, ' '));
    return m ? parseInt(m[1], 10) : null;
  }
  function creditBalanceSpan() {
    var panel = document.querySelector('flow-account-panel');
    if (!panel) return null;
    var els = panel.querySelectorAll('span, div');
    for (var i = 0; i < els.length; i++) {
      if (els[i].children.length > 0) continue;
      var t = (els[i].textContent || '').replace(/\s+/g, ' ').trim();
      if (/^\d+\s*kredit Google Flow$/i.test(t)) return els[i];
    }
    return null;
  }
  function creditPanelVisible() {
    var s = creditBalanceSpan();
    if (!s) return false;
    var r = s.getBoundingClientRect();
    return r.width > 0 && r.height > 0;
  }
  // Buka panel akun, baca saldo + jam refresh, tutup lagi.
  // Mengembalikan { balance, refresh } atau null bila gagal baca.
  async function readCreditBalance() {
    var opened = false;
    if (!creditPanelVisible()) {
      var av = document.querySelector('[aria-label="Detail akun"]');
      if (!av) { log('kredit: tombol Detail akun tidak ditemukan'); return null; }
      av.click();
      opened = true;
      var vis = await waitFor(function () { return creditPanelVisible() ? true : null; }, 6000, 'panel akun').catch(function () { return null; });
      if (!vis) { log('kredit: panel akun tidak tampil'); return null; }
    }
    var result = null;
    var span = creditBalanceSpan();
    if (span) {
      var m = /^(\d+)\s*kredit Google Flow$/i.exec((span.textContent || '').replace(/\s+/g, ' ').trim());
      if (m) result = { balance: parseInt(m[1], 10), refresh: '' };
    }
    var panel = document.querySelector('flow-account-panel');
    if (panel && result) {
      var rm = /Kredit diperbarui setiap hari pukul\s*([\d.]+)/i.exec((panel.textContent || '').replace(/\s+/g, ' '));
      if (rm) result.refresh = rm[1];
    }
    log('kredit: saldo terbaca ' + (result ? result.balance + ' kredit' + (result.refresh ? ' (refresh pukul ' + result.refresh + ')' : '') : 'GAGAL'));
    if (opened) {
      var closed = false;
      if (panel) {
        var btns = panel.querySelectorAll('button, [role="button"]');
        for (var i = 0; i < btns.length; i++) {
          var bt = (btns[i].textContent || '').trim().toLowerCase();
          var ba = (btns[i].getAttribute('aria-label') || '').toLowerCase();
          if (bt === 'close' || ba.indexOf('tutup') >= 0 || ba.indexOf('close') >= 0) { btns[i].click(); closed = true; break; }
        }
      }
      if (!closed) { var av2 = document.querySelector('[aria-label="Detail akun"]'); if (av2) av2.click(); }
      await sleep(500);
      if (creditPanelVisible()) log('kredit: panel akun masih terlihat sesudah ditutup (dilanjutkan)');
    }
    return result;
  }
  async function reportCredits(cost, bal) {
    try {
      await fetch(J.api_base + '/accounts/' + J.account_id + '/report-credits', {
        method: 'POST',
        headers: { 'Authorization': 'Bearer ' + J.api_token, 'Content-Type': 'application/json' },
        body: JSON.stringify({ job_id: J.id, cost: cost, balance: bal ? bal.balance : null, refresh: bal ? bal.refresh : '' })
      });
      log('kredit: laporan terkirim ke API (biaya ' + cost + ', saldo ' + (bal ? bal.balance : '?') + ')');
    } catch (e) {
      log('kredit: gagal melapor ke API: ' + e.message);
    }
  }
  // v2.18: sinyal tuntas untuk worker mode tunggu-tuntas. Dipanggil
  // di SEMUA jalan keluar run() (sukses, uji upload, observasi, error)
  // supaya worker tidak menunggu sampai batas waktu bila skrip sudah
  // selesai/berhenti.
  async function reportJobDone(ok, errMsg) {
    try {
      await fetch(J.api_base + '/accounts/' + J.account_id + '/report-complete', {
        method: 'POST',
        headers: { 'Authorization': 'Bearer ' + J.api_token, 'Content-Type': 'application/json' },
        body: JSON.stringify({ job_id: J.id, ok: !!ok, error: errMsg ? String(errMsg).slice(0, 200) : '' })
      });
      log('sinyal selesai terkirim (ok=' + !!ok + ')');
    } catch (e) {
      log('sinyal selesai gagal terkirim: ' + e.message);
    }
  }
  async function trustedClick(el) {
    if (!J.api_token || !J.api_base || !J.account_id) {
      humanClick(el);
      return 'human-fallback';
    }
    var r = el.getBoundingClientRect();
    var x = r.left + r.width / 2;
    var y = r.top + r.height / 2;
    var resp = await fetch(J.api_base + '/accounts/' + J.account_id + '/click', {
      method: 'POST',
      headers: { 'Authorization': 'Bearer ' + J.api_token, 'Content-Type': 'application/json' },
      body: JSON.stringify({ x: x, y: y })
    });
    if (!resp.ok) throw new Error('HTTP ' + resp.status);
    return 'trusted';
  }
  function humanClick(el) {
    var r = el.getBoundingClientRect();
    var x = r.left + r.width / 2, y = r.top + r.height / 2;
    var opts = { bubbles: true, cancelable: true, clientX: x, clientY: y, view: window };
    try { el.dispatchEvent(new PointerEvent('pointerdown', opts)); } catch (e) {}
    el.dispatchEvent(new MouseEvent('mousedown', opts));
    try { el.dispatchEvent(new PointerEvent('pointerup', opts)); } catch (e) {}
    el.dispatchEvent(new MouseEvent('mouseup', opts));
    el.dispatchEvent(new MouseEvent('click', opts));
  }
  function sleep(ms) { return new Promise(function (r) { setTimeout(r, ms); }); }
  function jsleep(min, max) { return sleep(min + Math.random() * (max - min)); }
  async function waitFor(fn, timeoutMs, label) {
    var start = Date.now();
    while (Date.now() - start < timeoutMs) {
      var v = fn();
      if (v) return v;
      await sleep(500);
    }
    throw new Error('timeout menunggu: ' + label);
  }
  function byAria(part) {
    return [...document.querySelectorAll('button')].find(function (e) {
      return (e.getAttribute('aria-label') || '').includes(part);
    });
  }
  // Teks kanonis elemen (lihat canonText di run): aria-label dulu, lalu
  // textContent dengan awalan ikon menempel dibuang, terakhir innerText.
  function ctext(e) {
    if (!e) return '';
    var a = (e.getAttribute('aria-label') || '').replace(/\s+/g, ' ').trim();
    if (a) return a;
    var t = (e.textContent || '').replace(/\s+/g, ' ').trim();
    var glues = ['play_circle', 'videocam', 'movie', 'image'];
    for (var gi = 0; gi < glues.length; gi++) {
      var g = glues[gi];
      if (t.indexOf(g) === 0 && t.length > g.length && /[A-Z]/.test(t.charAt(g.length))) {
        t = t.slice(g.length).trim();
        break;
      }
    }
    if (t) return t;
    return (e.innerText || '').replace(/\s+/g, ' ').trim();
  }
  function radioByText(part) {
    return [...document.querySelectorAll('button[role="radio"]')].find(function (e) {
      return (e.innerText || '').includes(part);
    });
  }
  function radioChecked(part) {
    var r = radioByText(part);
    return r && r.getAttribute('aria-checked') === 'true';
  }
  async function openSettings() {
    if (document.querySelector('button[role="radio"]')) return;
    var s = byAria('Pemicu setelan') || byAria('settings');
    if (!s) throw new Error('tombol setelan tidak ditemukan');
    s.click();
    await waitFor(function () { return document.querySelector('button[role="radio"]'); }, 8000, 'panel setelan');
    await sleep(400);
  }
  async function pickRadio(part, label) {
    if (radioChecked(part)) return;
    var r = await waitFor(function () { return radioByText(part); }, 8000, label);
    r.click();
    await jsleep(600, 1400);
  }
  // Teks tampilan durasi di panel ("4 Dtk") sebagai angka, atau null.
  function durationDisplay() {
    var found = null;
    [...document.querySelectorAll('div, span, p, label')].forEach(function (el) {
      if (found !== null || el.children.length > 0) return;
      var t = (el.textContent || '').replace(/\s+/g, ' ').trim();
      var m = /^(\d+)\s*Dtk$/i.exec(t);
      if (m) found = parseInt(m[1], 10);
    });
    return found;
  }
  async function setDuration(dur) {
    // Jalur radio dulu (Omni 1.1 / Veo memang punya radio durasi).
    if (radioChecked(dur + ' dtk')) return;
    if (radioByText(dur + ' dtk')) {
      await pickRadio(dur + ' dtk', 'durasi ' + dur + ' dtk');
      return;
    }
    // Jalur slider (Omni 1.2 Flash): kalibrasi dari teks tampilan.
    var slider = document.querySelector('input[type="range"][aria-label="Durasi"]');
    if (!slider) {
      // Bukan radio, bukan slider: biar pesan error lama yang bicara.
      await pickRadio(dur + ' dtk', 'durasi ' + dur + ' dtk');
      return;
    }
    if (durationDisplay() === dur) { log('durasi slider sudah ' + dur + ' dtk'); return; }
    var setter = Object.getOwnPropertyDescriptor(window.HTMLInputElement.prototype, 'value').set;
    var min = parseInt(slider.min, 10), max = parseInt(slider.max, 10);
    var seen = [];
    for (var i = min; i <= max; i++) {
      setter.call(slider, String(i));
      slider.dispatchEvent(new Event('input', { bubbles: true }));
      slider.dispatchEvent(new Event('change', { bubbles: true }));
      await jsleep(500, 800);
      var d = durationDisplay();
      if (d !== null && seen.indexOf(d) < 0) seen.push(d);
      if (d === dur) { log('durasi slider diatur: indeks ' + i + ' = ' + dur + ' dtk'); return; }
    }
    throw new Error('durasi ' + dur + ' dtk tidak tersedia di slider akun ini (pilihan: ' + seen.join(', ') + ' dtk)');
  }
  async function pickModel(name) {
    if (!name) return;
    var btn = byAria('rangkaian model');
    if (!btn) throw new Error('tombol model tidak ditemukan');
    if ((btn.innerText || '').includes(name)) return;
    btn.click();
    var item = await waitFor(function () {
      var items = [...document.querySelectorAll('[role="menuitem"]')].filter(function (e) {
        return (e.innerText || '').includes(name);
      });
      items.sort(function (a, b) { return a.innerText.length - b.innerText.length; });
      return items[0];
    }, 8000, 'model ' + name);
    item.click();
    await jsleep(600, 1400);
  }
  function fileFromData(fd) {
    var bin = atob(fd.base64);
    var arr = new Uint8Array(bin.length);
    for (var i = 0; i < bin.length; i++) arr[i] = bin.charCodeAt(i);
    var lower = (fd.name || '').toLowerCase();
    var type = 'image/jpeg';
    if (lower.endsWith('.png')) type = 'image/png';
    else if (lower.endsWith('.webp')) type = 'image/webp';
    else if (lower.endsWith('.gif')) type = 'image/gif';
    return new File([arr], fd.name, { type: type });
  }
  function setInputFiles(input, files) {
    var dt = new DataTransfer();
    files.forEach(function (f) { dt.items.add(f); });
    input.files = dt.files;
    input.dispatchEvent(new Event('input', { bubbles: true }));
    input.dispatchEvent(new Event('change', { bubbles: true }));
  }
  // PILIH ASET DI PICKER (v2.3 — dipetakan dari flow-dump35): picker
  // berisi tab (Semua/Gambar/Video/.../File yang diupload), tombol
  // "Upload media", daftar [role="option"] aset (teks kanonis = nama
  // atau judul + akhiran "Gambar"/"Video"), dan "Tambahkan ke perintah".
  // Bila aset bernama sama SUDAH ada di daftar, upload dilewati dan
  // aset itu langsung dipilih (usul user 2026-11-24: satu gambar bisa
  // dipakai ulang untuk banyak prompt). Versi lama gagal di sini:
  // tidur tetap 5 dtk, pencocokan nama rapuh, tanpa verifikasi —
  // file sebenarnya TERUNGGAH (muncul sebagai aset galeri
  // "Blue_peacock_..._17109a50.jpg") tapi tidak pernah terpilih/
  // tertempel, lalu job lanjut generate teks dan membakar kredit.
  function pickerOptions() {
    return [...document.querySelectorAll('[role="option"]')];
  }
  function nameCore(name) {
    return (name || '').replace(/\.[^.]+$/, '').replace(/[^a-z0-9]+/gi, '').toLowerCase();
  }
  function findOptionFor(name, pool) {
    var list = pool || pickerOptions();
    // 1) Nama file persis — aset unggahan tampil di daftar dengan nama
    // file + ekstensinya ("kura kura.jpg"), aset hasil generate tampil
    // dengan judul. Ini pembeda paling aman.
    var raw = (name || '').toLowerCase();
    if (raw) {
      var exact = list.find(function (e) { return ctext(e).toLowerCase().includes(raw); });
      if (exact) return exact;
    }
    // 2) Inti nama alfanumerik, hanya bila cukup panjang (>=10) — inti
    // pendek seperti "kurakura" (dari "kura kura.jpg") pernah menabrak
    // judul kartu lain "Beri kura-kura kacamata..." dan salah pilih.
    var core = nameCore(name);
    if (core.length < 10) return null;
    return list.find(function (e) {
      var t = ctext(e).replace(/[^a-z0-9]+/gi, '').toLowerCase();
      return t.includes(core.slice(0, 24));
    }) || null;
  }
  // Cegah dialog Open Windows (v2.6): klik "Upload media" membuat
  // Flow mengklik input file, dan WebView membuka dialog pilih berkas
  // yang tidak menutup sendiri (teramati 2026-11-24). Membatalkan
  // aksi bawaan klik pada input file menekan dialog itu; unggahan
  // DataTransfer memakai event change, bukan dialog. PERLU TES LIVE.
  var fileDlgGuardOn = false;
  function installFileDialogGuard() {
    if (fileDlgGuardOn) return;
    fileDlgGuardOn = true;
    document.addEventListener('click', function (e) {
      if (e.target && e.target.matches && e.target.matches('input[type="file"]')) {
        e.preventDefault();
      }
    }, true);
  }
  function addBtnEnabled() {
    var a = [...document.querySelectorAll('button')].find(function (e) {
      return ctext(e).indexOf('Tambahkan ke perintah') === 0;
    });
    return a && !a.disabled ? a : null;
  }
  // Klik opsi picker sampai BENAR-BENAR terseleksi (v2.11). Bukti
  // seleksi = tombol "Tambahkan ke perintah" menjadi aktif. Elemen
  // dicari ulang segar tiap percobaan karena daftar picker ter-render
  // ulang sesudah tiap penambahan (elemen lama bisa basi/meleset).
  async function selectAndAdd(getEl, name, attachedCheck) {
    for (var attempt = 1; attempt <= 3; attempt++) {
      if (attempt > 1) {
        // v2.27: pasang ulang saringan pencarian sebelum mencari
        // elemen lagi - daftar picker bisa ter-render ulang sesudah
        // klik dan saringannya ikut tereset.
        await pickerSearch(name);
      }
      var el = getEl();
      if (!el) throw new Error('aset tidak ditemukan di picker: ' + name);
      try { el.scrollIntoView({ block: 'center' }); } catch (e) {}
      await sleep(300);
      el.click();
      var add = await waitFor(function () { return addBtnEnabled(); }, 4000, 'Tambahkan aktif percobaan ' + attempt).catch(function (e) { return null; });
      if (add) {
        add.click();
        log('Tambahkan ke perintah diklik untuk: ' + name + (attempt > 1 ? ' (percobaan ke-' + attempt + ')' : ''));
        await sleep(1200);
        return;
      }
      // v2.27: klik opsi kadang langsung menempelkan aset ke
      // komposer tanpa tombol Tambahkan - chip bertambah berarti
      // berhasil (identitasnya diverifikasi pemanggil lewat src).
      if (attachedCheck && attachedCheck()) {
        log('klik langsung menempelkan aset tanpa tombol Tambahkan: ' + name);
        await sleep(800);
        return;
      }
      log('klik belum menyeleksi ' + name + ' (percobaan ' + attempt + ') - cari ulang elemen');
    }
    throw new Error('aset tidak terseleksi sesudah 3x klik: ' + name);
  }
  var assetSrcByName = {};
  function noteAssetSrc(optEl, name) {
    try {
      var im = optEl && optEl.querySelector ? optEl.querySelector('img') : null;
      var s = im ? (im.src || im.currentSrc || '') : '';
      if (s) assetSrcByName[name] = s;
    } catch (e) {}
  }
  // v2.20: identitas aset = src gambar di dalam opsi picker.
  function optionSrc(optEl) {
    try {
      var im = optEl && optEl.querySelector ? optEl.querySelector('img') : null;
      return im ? (im.src || im.currentSrc || '') : '';
    } catch (e) { return ''; }
  }
  function findOptionBySrc(src, pool) {
    if (!src) return null;
    var list = pool || pickerOptions();
    return list.find(function (e) { return optionSrc(e) === src; }) || null;
  }
  // v2.21: kolom pencarian picker. aria-label persis "Telusuri aset"
  // (berbeda dari kolom "Telusuri" global milik halaman Flow).
  function pickerSearchInput() {
    return document.querySelector('input[aria-label="Telusuri aset"]');
  }
  function setSearchValue(el, val) {
    try {
      var proto = el.constructor === HTMLTextAreaElement ? HTMLTextAreaElement.prototype : HTMLInputElement.prototype;
      var setter = Object.getOwnPropertyDescriptor(proto, 'value').set;
      setter.call(el, val);
      el.dispatchEvent(new Event('input', { bubbles: true }));
      el.dispatchEvent(new Event('change', { bubbles: true }));
    } catch (e) {}
  }
  // Ketik nama di Telusuri aset lalu tunggu saringannya stabil.
  // Hasil: elemen opsi yang cocok (pakai ulang), null (tersaring
  // kosong = aset belum ada), undefined (kolom tidak tersedia -
  // pemanggil jatuh ke pindai daftar seperti versi lama).
  async function pickerSearch(name) {
    var inp = pickerSearchInput();
    if (!inp) return undefined;
    try { inp.focus(); } catch (e) {}
    setSearchValue(inp, name);
    var emptyPolls = 0;
    var t0 = Date.now();
    while (Date.now() - t0 < 10000) {
      await sleep(400);
      var m = findOptionFor(name);
      if (m && ctext(m).indexOf('Mengupload') < 0) return m;
      if (pickerOptions().length === 0) {
        emptyPolls++;
        if (emptyPolls >= 3) return null;
      } else {
        emptyPolls = 0;
      }
    }
    return null;
  }
  async function pickerClearSearch() {
    var inp = pickerSearchInput();
    if (inp && inp.value) {
      setSearchValue(inp, '');
      await sleep(500);
    }
  }
  // v2.25: identitas aset dari src Flow = blob-id di /asb/<id>.
  function blobIdOf(src) {
    if (!src) return '';
    var m = /\/asb\/([^=]+)/.exec(src);
    return m ? m[1] : src;
  }
  // Peta blob-id -> nama berkas dari kartu galeri proyek: kartu
  // hasil upload berjudul nama berkas persis, dan img kartu memakai
  // blob-id yang sama dengan chip komposer untuk aset yang sama.
  function galleryNameByBlob() {
    var map = {};
    var all = document.querySelectorAll('body *');
    for (var i = 0; i < all.length; i++) {
      var e = all[i];
      if (e.children.length > 0) continue;
      var t = ctext(e);
      if (!t || t.length > 120) continue;
      if (!/\.(png|jpe?g|webp|mp4|mov)$/i.test(t)) continue;
      var n = e;
      var found = null;
      for (var lv = 0; lv < 6 && n && !found; lv++) {
        n = n.parentElement;
        if (n) found = n.querySelector('img');
      }
      if (found) {
        var b = blobIdOf(found.src);
        if (b && !map[b]) map[b] = t;
      }
    }
    return map;
  }
  // Benar bila chip komposer (daftar src berurutan) persis bahan
  // job ini: nama galeri untuk blob chip posisi i harus sama dengan
  // nama berkas job posisi i. Sekalian catat pemetaan src->nama
  // agar log susunan komposer terbaca.
  async function composerMatchesJob(fileDatas, chipSrcs) {
    if (chipSrcs.length !== fileDatas.length) {
      log('cek komposer: jumlah chip ' + chipSrcs.length + ' != jumlah bahan job ' + fileDatas.length);
      return false;
    }
    var names = galleryNameByBlob();
    for (var ci = 0; ci < fileDatas.length; ci++) {
      var nm = names[blobIdOf(chipSrcs[ci])];
      if (nm !== fileDatas[ci].name) {
        log('cek komposer: chip posisi ' + (ci + 1) + ' adalah "' + (nm || '?') + '", bukan "' + fileDatas[ci].name + '"');
        return false;
      }
      assetSrcByName[fileDatas[ci].name] = chipSrcs[ci];
    }
    return true;
  }
  // v2.14: catat SUSUNAN AKHIR chip bahan di komposer (kiri -> kanan).
  // Penomoran referensi Flow mengikuti susunan komposer ini. Pada
  // pengukuran terkendali di Ijanzahan (2026-11-26) susunan chip
  // terbukti SAMA PERSIS dengan urutan tempel (chip dicocokkan lewat
  // src gambar terhadap kartu galeri), jadi log ini menjaga buktinya
  // di setiap job sesudahnya. Diagnostik saja: tidak pernah melempar.
  function logComposerOrder() {
    try {
      var chips = [...document.querySelectorAll('img')].filter(function (im) {
        return (im.alt || '') === 'Gambar bahan';
      });
      chips.sort(function (a, b) {
        return a.getBoundingClientRect().x - b.getBoundingClientRect().x;
      });
      var srcs = chips.length > 0 ? chips.map(function (im) { return im.src || im.currentSrc || ''; }) : composerImgs();
      var names = srcs.map(function (s) {
        var hit = Object.keys(assetSrcByName).find(function (k) { return assetSrcByName[k] === s; });
        return hit || ('src:' + (s || '').slice(-12));
      });
      log('susunan komposer (kiri->kanan): ' + names.join(' | '));
    } catch (e) {
      log('susunan komposer tidak terbaca: ' + e.message);
    }
  }
  async function uploadViaPicker(openPickerEl, fileDatas) {
    // v2.10: satu siklus penuh per berkas. Picker Flow seleksi-tunggal:
    // memilih berkas berikutnya menggantikan pilihan sebelumnya, jadi
    // "Tambahkan ke perintah" harus diklik untuk SETIAP berkas selagi
    // ia terpilih, bukan sekali di akhir untuk semua.
    var startCount = composerImgs().length;
    for (var fi = 0; fi < fileDatas.length; fi++) {
      var fd = fileDatas[fi];
      if (pickerOptions().length === 0) {
        openPickerEl.click();
        await sleep(1500);
      }
      var chipsBefore = composerImgs();
      var wantSrc = '';
      // v2.21: cari dulu lewat Telusuri aset; pindai daftar penuh
      // hanya bila kolom pencarian tidak tersedia sama sekali.
      var hit = await pickerSearch(fd.name);
      var existing = hit || (hit === undefined ? findOptionFor(fd.name) : null);
      if (existing) {
        log(hit ? 'ditemukan lewat Telusuri aset, dipakai ulang: ' + ctext(existing) : 'aset sudah ada, dipakai ulang: ' + ctext(existing));
        noteAssetSrc(existing, fd.name);
        wantSrc = optionSrc(existing);
        await selectAndAdd(function () { return findOptionBySrc(wantSrc) || findOptionFor(fd.name); }, fd.name, function () { return composerImgs().length > chipsBefore.length; });
      } else {
        // v2.21: jalur upload berjalan di daftar penuh (terbukti
        // v2.20) - bersihkan saringan pencarian dulu.
        await pickerClearSearch();
        await sleep(800);
        var beforeSrcs = pickerOptions().map(function (e) { return optionSrc(e); });
        var upBtn = await waitFor(function () {
          return [...document.querySelectorAll('button')].find(function (e) {
            return ctext(e).includes('Upload media');
          });
        }, 10000, 'tombol Upload media');
        installFileDialogGuard();
        upBtn.click();
        var input = await waitFor(function () {
          return document.querySelector('input[type="file"]');
        }, 10000, 'input file');
        setInputFiles(input, [fileFromData(fd)]);
        log('file dikirim ke input: ' + fd.name + ' - menunggu aset muncul');
        var newOpt = await waitFor(function () {
          var now = pickerOptions();
          var byName = findOptionFor(fd.name, now);
          if (byName && ctext(byName).indexOf('Mengupload') < 0) return byName;
          // v2.20: hanya aset ber-src BARU yang boleh dianggap hasil
          // upload berkas ini. Aset lama yang baru ter-render (daftar
          // picker virtual) src-nya sudah ada di potret awal, jadi
          // tidak bisa lagi menyaru sebagai hasil upload.
          return now.find(function (e) {
            var s = optionSrc(e);
            return s && beforeSrcs.indexOf(s) < 0 && ctext(e).indexOf('Mengupload') < 0;
          }) || null;
        }, 60000, 'aset hasil unggahan muncul: ' + fd.name);
        log('aset unggahan muncul: ' + ctext(newOpt));
        // v2.22: jangan memilih dari daftar penuh yang bergejolak
        // sesudah upload (klik bisa mendarat di aset tetangga karena
        // simpul DOM dipakai ulang). Pilih dari daftar TERSARING
        // Telusuri aset seperti jalur pakai ulang: semua kandidat
        // di sana berkas yang sama, dan src identitas tertangkap
        // dari elemen yang stabil.
        var hit2 = await pickerSearch(fd.name);
        if (hit2) {
          log('hasil upload dipilih lewat Telusuri aset: ' + fd.name);
          noteAssetSrc(hit2, fd.name);
          wantSrc = optionSrc(hit2);
          await sleep(500);
          await selectAndAdd(function () { return findOptionBySrc(wantSrc) || findOptionFor(fd.name); }, fd.name, function () { return composerImgs().length > chipsBefore.length; });
        } else {
          log('PERINGATAN: pencarian sesudah upload gagal untuk ' + fd.name + ' - memakai cadangan daftar penuh');
          noteAssetSrc(newOpt, fd.name);
          wantSrc = optionSrc(newOpt);
          await selectAndAdd(function () {
            var bySrc = findOptionBySrc(wantSrc);
            if (bySrc && ctext(bySrc).indexOf('Mengupload') < 0) return bySrc;
            var f = findOptionFor(fd.name);
            if (f && ctext(f).indexOf('Mengupload') < 0) return f;
            return newOpt;
          }, fd.name, function () { return composerImgs().length > chipsBefore.length; });
        }
      }
      // Verifikasi per berkas (mode frame dikecualikan: verifikasinya
      // tetap di pemanggil seperti versi terbukti sebelumnya).
      if (J.mode !== 'frames_to_video') {
        await waitFor(function () {
          return composerImgs().length >= startCount + fi + 1 ? true : null;
        }, 15000, 'gambar tertempel di komposer: ' + fd.name);
        // v2.20: jumlah benar tidak cukup - chip yang BARU tertempel
        // harus aset yang dipilih untuk berkas ini (src sama persis).
        // Tidak cocok = berhenti sebelum generate, tanpa bakar kredit.
        if (wantSrc) {
          var freshChips = composerImgs().filter(function (s) { return chipsBefore.indexOf(s) < 0; });
          if (freshChips.length > 0 && freshChips.indexOf(wantSrc) < 0) {
            throw new Error('aset tertempel TIDAK COCOK untuk ' + fd.name + ' - job dihentikan sebelum generate');
          }
          if (freshChips.length > 0) log('identitas chip terverifikasi untuk: ' + fd.name);
        } else {
          log('pemeriksaan identitas dilewati: src tidak terbaca untuk ' + fd.name);
        }
      }
      log('tertempel di komposer (' + (fi + 1) + '/' + fileDatas.length + '): ' + fd.name);
      // v2.21: rapikan pencarian agar berkas berikutnya mulai bersih.
      await pickerClearSearch();
    }
  }
  // Gambar-gambar di wilayah komposer (leluhur kotak prompt) — bahan
  // yang tertempel (chip bahan / isi slot frame) muncul di sini.
  function composerImgs() {
    var box = document.querySelector('div[role="textbox"]');
    var out = [];
    var el = box;
    for (var i = 0; i < 6 && el; i++) {
      el = el.parentElement;
      if (el) {
        [...el.querySelectorAll('img')].forEach(function (im) {
          var s = im.src || im.currentSrc || '';
          if (s && out.indexOf(s) < 0) out.push(s);
        });
      }
    }
    return out;
  }

  (async function run() {
    try {
      banner('JOB ' + J.id.slice(0, 8) + ' mulai - ' + J.mode);
      // v2.15: mode UJI UPLOAD - prompt berawalan 'UJIUPLOAD:' membuat
      // skrip berhenti sesudah tempel terverifikasi + log susunan
      // komposer, TANPA mengisi prompt dan TANPA generate (tanpa bakar
      // kredit). Untuk uji tempel di akun/proyek baru sebelum produksi.
      var STOP_AFTER_UPLOAD = (J.prompt || '').indexOf('UJIUPLOAD:') === 0;
      if (STOP_AFTER_UPLOAD) log('mode UJI UPLOAD aktif: berhenti sesudah tempel, tanpa generate');
      // 1) Pastikan sudah di dalam proyek (ada kotak prompt). Alur masuk:
      // landing -> klik "Create with Google Flow" -> daftar proyek di
      // flow.google.com/ -> klik tautan proyek pertama (terakhir diubah).
      // Navigasinya SPA (Angular), konteks skrip tidak hilang.
      var tb = document.querySelector('div[role="textbox"]');
      if (!tb) {
        var clickedCreate = false, clickedProject = false;
        tb = await waitFor(function () {
          var box = document.querySelector('div[role="textbox"]');
          if (box) return box;
          var proj = document.querySelector('a[href^="/project/"]');
          if (proj && !clickedProject) { clickedProject = true; proj.click(); return null; }
          if (!clickedCreate) {
            var create = [...document.querySelectorAll('a,button')].find(function (e) {
              return (e.textContent || '').includes('Create with Google Flow');
            });
            if (create) { clickedCreate = true; create.click(); }
          }
          return null;
        }, 60000, 'kotak prompt proyek');
      }
      var isVideo = J.mode.indexOf('video') >= 0;

      // 2) Jenis + sub-mode lewat panel setelan
      banner('JOB ' + J.id.slice(0, 8) + ' atur mode...');
      await openSettings();
      await pickRadio(isVideo ? 'Video' : 'Gambar', 'jenis');
      if (isVideo) {
        await pickRadio(J.mode === 'frames_to_video' ? 'Frame' : 'Bahan', 'sub-mode video');
      }
      // 3) Model + rasio (panel masih terbuka)
      if (J.model) await pickModel(J.model);
      if (J.aspect_ratio) await pickRadio(J.aspect_ratio, 'rasio ' + J.aspect_ratio);
      // 3b) Parameter penuh (v2.6 — label radio dipetakan dari
      // flow-dump36: resolusi "360p"/"720p", durasi "4 dtk".."10 dtk",
      // jumlah "x1".."x4"). Kosong/0 = ikuti sisa setelan panel.
      if (isVideo && J.resolution) await pickRadio(J.resolution, 'resolusi ' + J.resolution);
      if (isVideo && J.duration) await setDuration(J.duration);
      if (J.count) await pickRadio('x' + J.count, 'jumlah x' + J.count);
      // 3c) Kredit (v2.17): biaya dibaca dari label saat setelan job
      // sudah terpasang penuh; saldo dibaca sesudah panel setelan
      // ditutup. Biaya > saldo = berhenti SEBELUM unggah/generate.
      var creditCost = creditCostNow();
      log('kredit: biaya job ini ' + (creditCost === null ? 'tidak terbaca' : creditCost + ' kredit'));
      var s2 = byAria('Pemicu setelan');
      if (s2) { s2.click(); await sleep(500); }
      var creditBal = await readCreditBalance();
      await reportCredits(creditCost, creditBal);
      if (creditCost !== null && creditBal && creditCost > creditBal.balance) {
        throw new Error('insufficient_credits: biaya ' + creditCost + ' kredit > sisa ' + creditBal.balance + ' kredit');
      }

      // 4) Unggah file bila ada. WAJIB terverifikasi tertempel di
      // komposer; gagal = job berhenti (jangan bakar kredit untuk
      // generate teks pada mode yang butuh gambar).
      var files = J.files_data || [];
      // v2.24: job tanpa bahan pun tidak boleh mewarisi chip asing.
      if (files.length === 0 && J.mode !== 'frames_to_video') {
        var strayChips = composerImgs();
        if (strayChips.length > 0) throw new Error('komposer tidak kosong (' + strayChips.length + ' chip) untuk job tanpa bahan - job berhenti sebelum generate; bersihkan komposer atau buka proyek baru');
      }
      if (files.length > 0) {
        banner('JOB ' + J.id.slice(0, 8) + ' unggah ' + files.length + ' file...');
        var imgsBeforeUp = composerImgs();
        var reuseComposer = false;
        if (J.mode !== 'frames_to_video' && imgsBeforeUp.length > 0) {
          // v2.24/v2.25: komposer tidak kosong - lanjut hanya bila
          // isinya persis bahan job ini dengan urutan yang sama
          // (identitas chip dibaca dari galeri proyek).
          reuseComposer = await composerMatchesJob(files, imgsBeforeUp);
          if (!reuseComposer) {
            throw new Error('komposer tidak kosong dan isinya tidak cocok dengan bahan job - job berhenti sebelum generate; bersihkan komposer atau buka proyek baru');
          }
          log('bahan sudah lengkap di komposer dengan urutan cocok - tempel dilewati');
        } else if (imgsBeforeUp.length > 0) {
          log('PERINGATAN: komposer tidak kosong saat job mulai (' + imgsBeforeUp.length + ' chip lama) - chip lama ikut menjadi referensi awal');
        }
        if (J.mode === 'frames_to_video') {
          var awal = await waitFor(function () {
            return [...document.querySelectorAll('button')].find(function (e) { return ctext(e).trim() === 'Awal'; });
          }, 10000, 'slot frame Awal');
          await uploadViaPicker(awal, [files[0]]);
          if (files.length > 1) {
            var akhir = [...document.querySelectorAll('button')].find(function (e) { return ctext(e).trim() === 'Akhir'; });
            if (akhir) await uploadViaPicker(akhir, [files[1]]);
          }
        } else if (!reuseComposer) {
          var addBtn = await waitFor(function () { return byAria('Tambahkan bahan'); }, 10000, 'tombol tambah bahan');
          await uploadViaPicker(addBtn, files);
        }
        if (reuseComposer) {
          log('komposer pakai-ulang terverifikasi: ' + imgsBeforeUp.length + ' bahan sesuai urutan job');
        } else {
          var verified = await waitFor(function () {
            var now = composerImgs();
            return now.some(function (s) { return imgsBeforeUp.indexOf(s) < 0; }) ? now : null;
          }, 15000, 'bahan terverifikasi tertempel di komposer').catch(function (e) { return null; });
          if (!verified) {
            throw new Error('upload tidak terverifikasi tertempel di komposer - job dihentikan sebelum generate');
          }
          log('upload terverifikasi: gambar tertempel di komposer');
        }
        logComposerOrder();
      }
      if (STOP_AFTER_UPLOAD) {
        log('MODE UJI UPLOAD: prompt & generate dilewati - job berhenti di sini (tanpa bakar kredit)');
        saveLog();
        await reportJobDone(true);
        banner('JOB ' + J.id.slice(0, 8) + ' UJI UPLOAD selesai - periksa log susunan komposer', true);
        return;
      }

      // 5) Isi prompt (awalan "OBS:" mengaktifkan mode observasi, dibuang)
      var OBS = (J.prompt || '').indexOf('OBS:') === 0;
      var PROMPT = OBS ? (J.prompt || '').slice(4).trim() : (J.prompt || '');
      banner('JOB ' + J.id.slice(0, 8) + ' isi prompt...');
      tb = document.querySelector('div[role="textbox"]');
      tb.focus();
      document.execCommand('selectAll', false, null);
      document.execCommand('insertText', false, PROMPT);
      await sleep(600);

      // 6) Potret kartu yang sudah ada, lalu klik generate.
      // Kartu media dikenali dari grup tombolnya: [judul][Favorit][...][Opsi lainnya].
      var CHROME = { 'Ciutkan': 1, 'Semua media': 1, 'Gambar': 1, 'Video': 1, 'Karakter': 1, 'Adegan': 1, 'Upload': 1, 'Favorit': 1, 'Gunakan kembali perintah': 1, 'Opsi lainnya': 1, 'Beranda': 1, 'Telusuri': 1, 'Setelan': 1, 'Bantuan produk': 1 };
      // TEKS KANONIS tombol (v2.2 — akar masalah semalaman, terbukti di
      // flow-dump33): judul kartu TIDAK ada di innerText (kosong!);
      // judul tinggal di aria-label, dan di textContent dengan awalan
      // ikon menempel ("imageSea turtle..."). innerText juga bergantung
      // pada render/visibilitas, aria-label & textContent tidak. Semua
      // pembacaan teks tombol di skrip ini memakai fungsi ini.
      function canonText(e) { return ctext(e); }
      function mediaCards() {
        var btns = [...document.querySelectorAll('button')];
        var cards = [];
        btns.forEach(function (b, i) {
          if ((b.getAttribute('aria-label') || '') !== 'Favorit') return;
          // Judul kartu = tombol berteks tepat SEBELUM grup ini, dinormalkan,
          // dan bukan label UI / nama ikon. Grup pratinjau urutannya terbalik
          // (kontrol dulu, judul sesudahnya) sehingga tersingkir oleh ini.
          var prev = btns[i - 1];
          var title = prev ? canonText(prev) : '';
          // Buang awalan ikon ligature: "play_circle Kucing..." -> "Kucing...",
          // "image Modern ..." -> "Modern ..."
          var ICON_WORDS = { image: 1, videocam: 1, movie: 1, play_circle: 1, dashboard: 1, accessibility_new: 1, drive_folder_upload: 1, folder: 1, delete: 1, add: 1, search: 1, help: 1, settings_2: 1, more_vert: 1, home: 1, filter_list: 1, spark_off: 1, arrow_forward: 1, push_pin: 1, keyboard_arrow_up: 1, keyboard_return: 1, favorite: 1, redo: 1, download: 1, share: 1, edit: 1, flag: 1, content_copy: 1, video_library: 1, photo_library: 1, play_movies: 1, add_2: 1, left_panel_close: 1 };
          var firstWord = title.split(' ')[0];
          if (ICON_WORDS[firstWord] || (/^[a-z0-9_]+$/.test(firstWord) && firstWord.indexOf('_') >= 0 && firstWord.indexOf('.') < 0)) {
            title = title.slice(firstWord.length).trim();
          }
          if (!title || CHROME[title]) return;
          if (title.indexOf('Ciutkan') >= 0) return;
          // Nama ikon ligature: satu kata snake_case tanpa titik (nama file
          // seperti "grid_1.png" punya titik, jadi lolos).
          if (/^[a-z0-9_]+$/.test(title) && title.indexOf('.') < 0) return;
          var opt = null;
          for (var j = i; j < Math.min(btns.length, i + 4); j++) {
            if ((btns[j].getAttribute('aria-label') || '') === 'Opsi lainnya') { opt = btns[j]; break; }
          }
          if (opt) cards.push({ title: title, opt: opt, btn: prev });
        });
        return cards;
      }
      // Target utama unduhan: grup pratinjau. Polanya [Favorit][...]
      // [Opsi lainnya] lalu tombol judul SETELAH grup (kebalikan kartu
      // grid). Grup Favorit pertama di halaman = milik pratinjau, dan
      // sesudah generate selesai pratinjau menampilkan hasil terbaru.
      function previewTarget() {
        var btns = [...document.querySelectorAll('button')];
        for (var i = 0; i < btns.length; i++) {
          if ((btns[i].getAttribute('aria-label') || '') !== 'Favorit') continue;
          // Bedakan dari kartu grid: Favorit kartu grid tepat didahului
          // judulnya sendiri; Favorit pratinjau didahului tombol UI lain.
          var prevTx = i > 0 ? (btns[i - 1].innerText || '').replace(/\s+/g, ' ').trim() : '';
          var prevIsTitle = prevTx && !CHROME[prevTx] && prevTx.indexOf('Ciutkan') < 0 && !/^[a-z0-9_]+$/.test(prevTx);
          if (prevIsTitle) continue;
          var opt = null;
          var j = i;
          for (; j < Math.min(btns.length, i + 4); j++) {
            if ((btns[j].getAttribute('aria-label') || '') === 'Opsi lainnya') { opt = btns[j]; break; }
          }
          if (!opt) continue;
          var title = '';
          for (var k = j + 1; k < Math.min(btns.length, j + 3); k++) {
            var tx = canonText(btns[k]);
            if (tx) { title = tx; break; }
          }
          if (title) return { title: title, opt: opt };
        }
        return null;
      }
      // Target v2.1: judul BARU (teks tombol yang tidak ada di potret
      // awal, berbentuk kalimat). Menunya = "Opsi lainnya" terdekat dari
      // tombol judul itu: mundur (grup pratinjau) atau maju (grup grid).
      function newTitleTarget() {
        var btns = [...document.querySelectorAll('button')];
        for (var i = 0; i < btns.length; i++) {
          var tx = canonText(btns[i]);
          if (!tx || beforeTexts[tx]) continue;
          var bareTx = tx.replace(/^(play_circle|videocam|movie|image)\s+/, '');
          if (bareTx.length < 10 || bareTx.indexOf(' ') < 0) continue;
          if (CHROME[tx] || tx.indexOf('Ciutkan') >= 0) continue;
          var opt = null;
          for (var k = i - 1; k >= Math.max(0, i - 3) && !opt; k--) {
            if ((btns[k].getAttribute('aria-label') || '') === 'Opsi lainnya') opt = btns[k];
          }
          for (var j = i + 1; j < Math.min(btns.length, i + 5) && !opt; j++) {
            if ((btns[j].getAttribute('aria-label') || '') === 'Opsi lainnya') opt = btns[j];
          }
          if (opt) return { title: tx, opt: opt, btn: btns[i] };
        }
        return null;
      }
      // Semua judul baru sekaligus (untuk jumlah hasil x2/x3/x4).
      function newTitleTargets() {
        var out = [];
        var btns = [...document.querySelectorAll('button')];
        for (var i = 0; i < btns.length; i++) {
          var tx = canonText(btns[i]);
          if (!tx || beforeTexts[tx]) continue;
          var bareTx = tx.replace(/^(play_circle|videocam|movie|image)\s+/, '');
          if (bareTx.length < 10 || bareTx.indexOf(' ') < 0) continue;
          if (CHROME[tx] || tx.indexOf('Ciutkan') >= 0) continue;
          var opt = null;
          for (var k = i - 1; k >= Math.max(0, i - 3) && !opt; k--) {
            if ((btns[k].getAttribute('aria-label') || '') === 'Opsi lainnya') opt = btns[k];
          }
          for (var j = i + 1; j < Math.min(btns.length, i + 5) && !opt; j++) {
            if ((btns[j].getAttribute('aria-label') || '') === 'Opsi lainnya') opt = btns[j];
          }
          if (opt) out.push({ title: tx, opt: opt, btn: btns[i] });
        }
        return out;
      }
      // Galeri adalah daftar virtual: kartu hanya ter-render bila areanya
      // terlihat. Gulir semua wadah yang bisa digulir ke atas agar kartu
      // terbaru (urutan pertama) ikut ter-render.
      function scrollGalleryTop() {
        try { window.scrollTo(0, 0); } catch (e) {}
        var any = document.querySelector('video,img');
        var el = any;
        while (el && el !== document.body) {
          if (el.scrollHeight > el.clientHeight + 40) { el.scrollTop = 0; }
          el = el.parentElement;
        }
      }
      scrollGalleryTop();
      await sleep(1000);
      // Tunggu jumlah kartu stabil sebelum memotret (v2.7): galeri
      // virtual merender bertahap; potret terlalu dini membuat kartu
      // lama (mis. hasil manual user tepat sebelum job) terbaca
      // sebagai "judul baru" dan ikut terunduh (kejadian zip 2026-11-25).
      var snapPrev = -1, snapStable = 0, snapStart = Date.now();
      while (snapStable < 2 && Date.now() - snapStart < 6000) {
        var snapCount = mediaCards().length;
        if (snapCount === snapPrev) snapStable++; else snapStable = 0;
        snapPrev = snapCount;
        if (snapStable < 2) await sleep(800);
      }
      var beforeCards = mediaCards();
      var beforeTitles = {};
      beforeCards.forEach(function (c) { beforeTitles[c.title] = true; });
      // Potret mentah: SEMUA teks tombol di halaman (untuk v2.1).
      var beforeTexts = {};
      [...document.querySelectorAll('button')].forEach(function (b) {
        var t = canonText(b);
        if (t) beforeTexts[t] = true;
      });
      // v2.13: nama file masukan job ini + label tombol UI tidak pernah
      // boleh jadi target unduh, walau potret awal gagal membacanya.
      var excludeTitles = {};
      (J.files_data || []).forEach(function (f) { excludeTitles[f.name] = true; });
      excludeTitles['Hapus'] = true;
      excludeTitles['Delete'] = true;
      Object.keys(excludeTitles).forEach(function (t) { beforeTitles[t] = true; beforeTexts[t] = true; });
      log('potret awal (' + beforeCards.length + ' kartu): ' + beforeCards.map(function (c) { return c.title; }).join(' | ') + ' video=' + document.querySelectorAll('video').length);

      // Peringatan yang sudah menggantung di halaman (sisa percobaan
      // sebelumnya) = jangan bakar percobaan baru; lapor & berhenti.
      await abortIfWarned('sebelum generate');
      var gen = await waitFor(function () {
        var g = byAria('Mulai pembuatan');
        return g && !g.disabled ? g : null;
      }, 10000, 'tombol generate aktif');
      // Cari ulang tombol tepat sebelum klik (elemen bisa diganti Flow
      // setelah prompt terisi; referensi lama bisa basi).
      var genFresh = byAria('Mulai pembuatan');
      if (genFresh && !genFresh.disabled) gen = genFresh;
      var how = 'human';
      try {
        how = await trustedClick(gen);
      } catch (e) {
        log('klik terpercaya gagal (' + e.message + '), fallback humanClick');
        humanClick(gen);
      }
      log('generate diklik (' + how + '), mode ' + J.mode);
      banner('JOB ' + J.id.slice(0, 8) + ' GENERATE DIKLIK - ' + J.mode + ' (menunggu hasil...)', true);

      // 7-OBS) Mode observasi: jangan klik apa pun; catat keadaan mentah
      // halaman tiap 5 detik selama 8 menit, lalu simpan log.
      if (OBS) {
        log('MODE OBSERVASI - tidak ada klik sesudah generate');
        var obsDeadline = Date.now() + 8 * 60 * 1000;
        while (Date.now() < obsDeadline) {
          await sleep(5000);
          var vids = [...document.querySelectorAll('video')].map(function (v) {
            var s = v.currentSrc || v.src || '';
            return 'rs' + v.readyState + '/d' + (isNaN(v.duration) ? '?' : Math.round(v.duration)) + '/' + (s ? s.slice(0, 24) : 'nosrc');
          });
          var bt = document.body.innerText || '';
          var pcts = (bt.match(/\d{1,3}\s?%/g) || []).slice(0, 3).join(',');
          var kw = '';
          var low = bt.toLowerCase();
          ['membuat', 'sedang', 'menghasilkan', 'proses', 'tunggu'].forEach(function (k) {
            var ix = low.indexOf(k);
            if (ix >= 0 && !kw) kw = bt.slice(Math.max(0, ix - 20), ix + 60).replace(/\s+/g, ' ');
          });
          log('obs video=' + vids.length + ' [' + vids.join(' ; ') + '] img=' + document.querySelectorAll('img').length + ' menuitem=' + document.querySelectorAll('[role="menuitem"]').length + ' pct=[' + pcts + '] kw=[' + kw + ']');
        }
        saveLog();
        await reportJobDone(true);
        banner('JOB ' + J.id.slice(0, 8) + ' OBSERVASI selesai - kirim file akariu-log ke Mumus', true);
        return;
      }

      // 7) Tunggu selesai dengan SINYAL PERSEN (terbukti dari log
      // observasi 2026-11-24: selama membuat, halaman menampilkan "N%"
      // yang naik sampai 100%, lalu hilang — hilangnya = selesai).
      // Setelah selesai, unduh kartu terbaru: yang judulnya baru bila
      // terdeteksi; bila tidak, kartu pertama galeri (terurut terbaru
      // dulu). Cadangan: bila persen tak pernah muncul dalam 90 detik,
      // tetap coba targetkan kartu (menu tanpa Download akan ditutup
      // lagi dan menunggu).
      var deadline = Date.now() + 8 * 60 * 1000;
      var startWait = Date.now();
      var downloaded = false;
      var seenPct = false;
      var quietPolls = 0;
      var downloadedTitles = {};
      var downloadAttempts = {};
      var evalStart = 0;
      var sawAnyTarget = false;
      var doneQuiet = 0;
      // v2.18: unduh otomatis MATI (setelan panel) — tunggu sinyal
      // persen selesai saja, lalu tandai fase unduh terlewati; hasil
      // tetap di galeri untuk diunduh manual.
      if (J.auto_download === false) {
        log('unduh otomatis MATI (setelan panel): menunggu generate selesai tanpa mengunduh');
        var offSeen = false;
        var offQuiet = 0;
        while (Date.now() < deadline) {
          await sleep(4000);
          await abortIfWarned('saat menunggu hasil (unduh mati)');
          var pctOff = (document.body.innerText || '').match(/\d{1,3}\s?%/g);
          if (pctOff) { offSeen = true; offQuiet = 0; continue; }
          if (offSeen) { offQuiet++; if (offQuiet >= 2) break; }
          else if (Date.now() - startWait > 120 * 1000) break;
        }
        downloaded = true;
        banner('JOB ' + J.id.slice(0, 8) + ' generate selesai (unduh otomatis mati) - hasil di galeri Flow', true);
      }
      while (Date.now() < deadline && !downloaded) {
        await sleep(4000);
        // Peringatan bisa muncul kapan saja selama menunggu (itulah
        // pola kejadian 2026-11-24: generate ditolak dengan pesan).
        await abortIfWarned('saat menunggu hasil');
        var pctNow = (document.body.innerText || '').match(/\d{1,3}\s?%/g);
        if (pctNow) {
          if (!seenPct) log('progres persen muncul: ' + pctNow.join(','));
          seenPct = true;
          quietPolls = 0;
          continue;
        }
        if (seenPct) {
          quietPolls++;
          log('persen hilang, poll tenang ke-' + quietPolls);
          if (quietPolls < 2) continue;
        } else if (Date.now() - startWait < 90000) {
          continue;
        }
        if (!evalStart) evalStart = Date.now();
        var allNewRaw = newTitleTargets().filter(function (t) { return !downloadedTitles[t.title]; });
        // v2.12: kartu yang sudah 2x dicoba diunduh tidak dicoba lagi.
        var allNew = allNewRaw.filter(function (t) { return (downloadAttempts[t.title] || 0) < 2; });
        // Batasi target sebanyak sisa jatah count job (v2.7): judul
        // baru di luar jatah (mis. karya manual user yang baru
        // ter-render) TIDAK diunduh — pada 2026-11-25 target ekstra
        // membuat Flow mengirim zip berisi aset proyek. Galeri
        // terurut terbaru dulu, jadi target pertama = hasil job ini.
        var remainingSlots = Math.max(0, (parseInt(J.count, 10) || 1) - Object.keys(downloadedTitles).length);
        var targets = allNew.slice(0, remainingSlots);
        if (allNew.length > targets.length) {
          log('judul baru ekstra diabaikan (di luar count): ' + allNew.slice(targets.length).map(function (t) { return t.title; }).join(' | '));
        }
        if (targets.length > 0) log('judul baru terdeteksi: ' + targets.map(function (t) { return t.title; }).join(' | '));
        var gridBlocked = false;
        if (targets.length === 0 && Object.keys(downloadedTitles).length === 0) {
          scrollGalleryTop();
          await sleep(1500);
          var nowCards = mediaCards();
          var fresh = nowCards.filter(function (c) { return !beforeTitles[c.title]; });
          if (fresh.length === 0 && nowCards.length > beforeCards.length) {
            fresh = nowCards.slice(0, nowCards.length - beforeCards.length);
          }
          if (fresh.length === 0 && nowCards.length > 0) {
            fresh = [nowCards[0]];
          }
          fresh = fresh.filter(function (c) { return !excludeTitles[c.title]; });
          if (fresh.length > 0 && (downloadAttempts[fresh[0].title] || 0) < 2) targets = [fresh[0]];
          else if (fresh.length > 0) gridBlocked = true;
          log('target grid: [' + fresh.map(function (c) { return c.title; }).join(' | ') + '] dari ' + nowCards.length + ' kartu');
        }
        if (targets.length > 0) sawAnyTarget = true;
        if (targets.length === 0) {
          // v2.13: tidak ada kartu hasil sama sekali 2 menit sesudah
          // fase unduh mulai -> kemungkinan generate gagal di sisi
          // Flow (persen hilang tanpa kartu baru). Berhenti dengan
          // pesan jujur alih-alih memburu kartu lain.
          if (!sawAnyTarget && allNewRaw.length === 0 && evalStart && Date.now() - evalStart > 120000) {
            throw new Error('hasil tidak muncul di galeri 2 menit sesudah generate - kemungkinan generate gagal di sisi Flow; periksa galeri manual');
          }
          // v2.12: kandidat unduh ADA tapi semuanya sudah 2x dicoba
          // dan belum satu pun berhasil -> menyerah dengan pesan
          // jelas, jangan berputar sampai batas 8 menit (kejadian
          // unduh proyek berulang 2026-11-26).
          if (Object.keys(downloadedTitles).length === 0 && (allNewRaw.length > 0 || gridBlocked)) {
            throw new Error('unduh otomatis menyerah: kartu hasil sudah 2x dicoba tetapi menu unduh tak kunjung benar - unduh manual dari galeri');
          }
          // Sudah ada yang terunduh dan tak ada judul baru tersisa
          // selama 2 poll berturut-turut -> selesai (jumlah hasil
          // x2/x3/x4 diunduh satu per satu di putaran sebelumnya).
          if (Object.keys(downloadedTitles).length > 0) {
            doneQuiet++;
            if (doneQuiet >= 2) downloaded = true;
          }
          continue;
        }
        doneQuiet = 0;
        for (var ti2 = 0; ti2 < targets.length; ti2++) {
          var target = targets[ti2];
          downloadAttempts[target.title] = (downloadAttempts[target.title] || 0) + 1;
          log('buka menu kartu: ' + target.title + ' (percobaan unduh ke-' + downloadAttempts[target.title] + ')');
          var menuOpt = target.opt;
          if (target.btn) {
            // Paksa kartu jadi terpilih/pratinjau dulu (resep perbaikan
            // corgi yang terbukti), lalu pakai menu milik pratinjau bila
            // pratinjau benar menampilkan kartu ini.
            target.btn.click();
            await sleep(1500);
            var pt = previewTarget();
            if (pt && pt.title === target.title) {
              menuOpt = pt.opt;
              log('memakai menu pratinjau untuk: ' + pt.title);
            }
          }
          // v2.12: potret item menu SEBELUM klik; item unduh hanya
          // dicari di antara item yang BARU muncul sesudahnya (menu
          // kartu yang benar), dan item berbau proyek dilarang.
          var menuBefore = new Set([...document.querySelectorAll('[role="menuitem"]')]);
          menuOpt.click();
          await sleep(2000);
          var freshItems = [...document.querySelectorAll('[role="menuitem"]')].filter(function (e) { return !menuBefore.has(e); });
          var dlPool = freshItems.length > 0 ? freshItems : [...document.querySelectorAll('[role="menuitem"]')];
          var dl = dlPool.find(function (e) { return (e.innerText || '').trim() === 'Download'; })
            || dlPool.find(function (e) {
              var t = e.innerText || '';
              return /download/i.test(t) && !/proyek|project/i.test(t);
            });
          if (dl) {
            var dlBefore = new Set([...document.querySelectorAll('[role="menuitem"]')]);
            dl.click();
            // Submenu resolusi: pilih sesuai parameter job
            // download_resolution (mis. "720p"), bawaan "Ukuran asli".
            // Sama seperti di atas: utamakan item yang baru muncul.
            await sleep(2000);
            var want = J.download_resolution || 'Ukuran asli';
            var subFresh = [...document.querySelectorAll('[role="menuitem"]')].filter(function (e) { return !dlBefore.has(e); });
            var subPool = subFresh.length > 0 ? subFresh : [...document.querySelectorAll('[role="menuitem"]')];
            var res = subPool.find(function (e) {
              return (e.innerText || '').includes(want);
            });
            if (!res && want !== 'Ukuran asli') {
              res = subPool.find(function (e) {
                return (e.innerText || '').includes('Ukuran asli');
              });
            }
            if (res) {
              res.click();
              downloadedTitles[target.title] = true;
              log('resolusi diklik: ' + want + ' untuk kartu: ' + target.title);
              await sleep(1000);
            } else {
              document.dispatchEvent(new KeyboardEvent('keydown', { key: 'Escape', bubbles: true }));
              await sleep(300);
            }
          } else {
            document.dispatchEvent(new KeyboardEvent('keydown', { key: 'Escape', bubbles: true }));
            await sleep(300);
          }
        }
        if (Object.keys(downloadedTitles).length > 0) {
          banner('JOB ' + J.id.slice(0, 8) + ' perintah unduh dikirim (' + Object.keys(downloadedTitles).length + ' hasil) - periksa folder flow-downloads', true);
        }
        // Jatah job terpenuhi -> selesai segera, jangan menunggu
        // poll tenang (v2.7).
        if (Object.keys(downloadedTitles).length >= (parseInt(J.count, 10) || 1)) {
          downloaded = true;
          log('kuota unduhan job terpenuhi: ' + Object.keys(downloadedTitles).length + ' hasil');
        }
      }
      if (!downloaded) {
        log('timeout 8 menit tanpa unduhan');
        banner('JOB ' + J.id.slice(0, 8) + ' generate diklik, hasil belum terunduh otomatis (timeout 8 mnt) - unduh manual dari galeri');
      }
      // Kredit (v2.17): baca ulang saldo sesudah job selesai supaya
      // catatan panel selalu segar (sekaligus kalibrasi: saldo harus
      // berkurang persis sebesar biaya yang terbaca di awal job).
      var creditBalAfter = await readCreditBalance();
      if (creditBalAfter) await reportCredits(null, creditBalAfter);
      saveLog();
      await reportJobDone(true);
    } catch (err) {
      log('ERROR: ' + err.message);
      saveLog();
      await reportJobDone(false, err.message);
      banner('JOB ' + J.id.slice(0, 8) + ' ERROR: ' + err.message);
    }
  })();
})();
