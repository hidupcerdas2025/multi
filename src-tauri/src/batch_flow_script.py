#!/usr/bin/env python3
# ============================================================
# BATCH FLOW - AKARIUMULTI
# Satu berkas, dipakai terus-terusan. Atur SETELAN di bawah
# SEKALI saja, sesudah itu setiap jalan cukup satu perintah:
#
#     py batch-flow.py
#
# atau klik dua kali JALANKAN.bat.
# Skrip membaca semua subfolder segmen di FOLDER_BAHAN,
# menjalankan job Flow bergiliran antar akun sampai
# hasilnya mendarat di FOLDER_HASIL, dan berhenti sesuai aturan:
# dua kegagalan berturut-turut berhenti, satu peringatan
# akun menghentikan semuanya hari itu.
# ============================================================

# ---------------- SETELAN (atur sekali) ----------------
TOKEN = "TEMPEL_TOKEN_DI_SINI"   # token API Anda: panel Otomasi AI >
                        # KONEKSI API > Salin. Rahasia, jangan dibagikan.
FOLDER_BAHAN = r"D:\batch-video\STORYBOARD"      # folder berisi subfolder
                        # segmen (gambar 01/02/03 + prompt.txt)
FOLDER_HASIL = r"D:\batch-video\HASIL"  # folder tujuan video jadi;
                        # samakan dengan Folder Hasil di panel Otomasi AI
AKUN_ROTASI = [         # nama akun Flow PERSIS seperti nama akun yang
                        # Anda tambahkan di aplikasi AkariuMulti.
                        # Dipakai bergiliran, satu job per akun.
                        # Beri tanda # di depan nama untuk melewati akun
                        # (mis. sedang karantina); hapus # untuk memakai lagi.
    "Akun1",
    "Akun2",
    "Akun3",
    # "Akun4",
]
MODEL = "Omni 1.2 Flash"
RESOLUSI = "720p"
DURASI = 8              # detik; 720p x 8 = 24 kredit per job
RASIO = "9:16"
BASE = "http://127.0.0.1:8765"
# ---------------------------------------------------------

import base64
import json
import os
import sys
import time
import urllib.request

ROOT = os.path.dirname(os.path.abspath(__file__))
SELESAI = os.path.join(ROOT, "selesai.txt")

def req(method, path, payload=None):
    data = None
    headers = {"Authorization": "Bearer " + TOKEN}
    if payload is not None:
        data = json.dumps(payload).encode("utf-8")
        headers["Content-Type"] = "application/json; charset=utf-8"
    r = urllib.request.Request(BASE + path, data=data, headers=headers, method=method)
    with urllib.request.urlopen(r, timeout=30) as resp:
        return json.loads(resp.read().decode("utf-8"))

def akun_flow():
    items = req("GET", "/accounts")
    if isinstance(items, dict):
        items = items.get("accounts", [])
    return {a["name"]: a["id"] for a in items if "flow.google" in (a.get("url") or "")}

def segmen_di(folder):
    # Satu subfolder = satu job. Ada gambar + prompt.txt =
    # assets_to_video. Hanya prompt.txt = text_to_video.
    # Baris pertama prompt boleh berisi direktif mode, mis.
    # /mode:text_to_image (atau text_to_video / image_to_image);
    # baris itu tidak ikut terkirim sebagai prompt.
    hasil = []
    for nama in sorted(os.listdir(folder)):
        d = os.path.join(folder, nama)
        if not os.path.isdir(d):
            continue
        berkas = sorted(os.listdir(d))
        if "prompt.txt" not in berkas:
            continue
        gambar = [b for b in berkas if b.lower().endswith((".jpg", ".jpeg", ".png"))]
        hasil.append((nama, d, gambar))
    return hasil

def baca_prompt(d, gambar):
    teks = open(os.path.join(d, "prompt.txt"), encoding="utf-8").read().strip()
    mode = "assets_to_video" if gambar else "text_to_video"
    baris = teks.splitlines()
    if baris and baris[0].strip().lower().startswith("/mode:"):
        mode = baris[0].strip()[6:].strip().lower()
        teks = "\n".join(baris[1:]).strip()
    return mode, teks

def baca_selesai():
    if not os.path.exists(SELESAI):
        return set()
    return set(l.strip() for l in open(SELESAI, encoding="utf-8") if l.strip())

def catat_selesai(nama):
    with open(SELESAI, "a", encoding="utf-8") as f:
        f.write(nama + "\n")

def jalankan_satu(folder, d, gambar, akun_nama, akun_id):
    mode, prompt = baca_prompt(d, gambar)
    files = []
    for g in gambar:
        with open(os.path.join(d, g), "rb") as fh:
            files.append({"name": g, "data_base64": base64.b64encode(fh.read()).decode()})
    payload = {
        "account_id": akun_id,
        "mode": mode,
        "aspect_ratio": RASIO,
        "count": 1,
        "prompt": prompt,
        "files": files,
        "result_name": folder,
    }
    if "video" in mode:
        payload["model"] = MODEL
        payload["resolution"] = RESOLUSI
        payload["duration"] = DURASI
    # Mode gambar: model/resolusi unduhan mengikuti default
    # panel Otomasi AI (model gambar, mis. Nano Banana 3).
    job = req("POST", "/jobs", payload)
    jid = job.get("job_id") or job.get("id")
    print(time.strftime("[%H:%M:%S]"), folder, "@", akun_nama, mode, "terkirim (%d berkas)" % len(files), flush=True)
    batas = time.time() + 25 * 60
    tahap_terakhir = None
    while time.time() < batas:
        time.sleep(10)
        st = req("GET", "/jobs/" + jid)
        status, tahap = st.get("status"), st.get("stage")
        if tahap != tahap_terakhir:
            print("   ", status, "/", tahap, flush=True)
            tahap_terakhir = tahap
        if status in ("done", "failed", "cancelled"):
            err = st.get("error") or ""
            print(time.strftime("[%H:%M:%S]"), "HASIL", folder, "@", akun_nama, ":", status, err, flush=True)
            return status, err
    print("HASIL", folder, ": timeout 25 menit", flush=True)
    return "failed", "timeout"

def main():
    if TOKEN.startswith("TEMPEL"):
        sys.exit("Isi TOKEN di bagian SETELAN atas berkas ini dulu (panel Otomasi AI > KONEKSI API).")
    if not os.path.isdir(FOLDER_BAHAN):
        sys.exit("FOLDER_BAHAN tidak ditemukan: " + FOLDER_BAHAN)
    os.makedirs(FOLDER_HASIL, exist_ok=True)
    try:
        sehat = req("GET", "/health")
    except Exception as e:
        sys.exit("Tidak bisa menghubungi AkariuMulti di " + BASE + " - aplikasinya sudah jalan? (" + str(e) + ")")
    print("AkariuMulti:", sehat)
    semua = akun_flow()
    rotasi = []
    for n in AKUN_ROTASI:
        if n in semua:
            rotasi.append((n, semua[n]))
        else:
            print("PERINGATAN: akun tidak ditemukan, dilewati:", n)
    if not rotasi:
        sys.exit("Tidak ada akun rotasi yang ditemukan. Periksa AKUN_ROTASI.")
    print("Rotasi akun:", ", ".join(n for n, _ in rotasi))
    selesai = set() if "--semua" in sys.argv else baca_selesai()
    antrean = [(f, d, g) for f, d, g in segmen_di(FOLDER_BAHAN) if f not in selesai]
    if not antrean:
        print("Tidak ada segmen baru di", FOLDER_BAHAN, "(yang sudah done tercatat di selesai.txt; --semua untuk mengulang).")
        return
    print("Segmen antre:", len(antrean), "| bahan:", FOLDER_BAHAN, "| hasil:", FOLDER_HASIL)
    gagal_berturut = 0
    ringkasan = []
    kredit_habis = set()   # akun yang terbukti kehabisan kredit run ini
    penunjuk = 0
    for folder, d, gambar in antrean:
        if gagal_berturut >= 2:
            print("STOP: 2 kegagalan berturut-turut -", folder, "dilewati")
            ringkasan.append((folder, "-", "dilewati-stop"))
            continue
        status, err, akun_nama = "failed", "semua akun rotasi kehabisan kredit", "-"
        dicoba = 0
        while dicoba < len(rotasi):
            akun_nama, akun_id = rotasi[penunjuk % len(rotasi)]
            penunjuk += 1
            if akun_nama in kredit_habis:
                dicoba += 1
                continue
            dicoba += 1
            try:
                status, err = jalankan_satu(folder, d, gambar, akun_nama, akun_id)
            except Exception as e:
                status, err = "failed", str(e)
                print("HASIL", folder, ": gagal -", err, flush=True)
            if status == "failed" and "insufficient_credits" in err:
                # Bukan kegagalan batch: akun ini habis, coba akun
                # berikutnya untuk segmen yang sama.
                print("   ", akun_nama, "kehabisan kredit - cari akun lain...", flush=True)
                kredit_habis.add(akun_nama)
                continue
            break
        if status == "done":
            gagal_berturut = 0
            catat_selesai(folder)
            ringkasan.append((folder, akun_nama, "done"))
        elif "insufficient_credits" in err or err == "semua akun rotasi kehabisan kredit":
            print("STOP: tidak ada akun rotasi yang kreditnya cukup untuk", folder)
            ringkasan.append((folder, "-", "kredit habis semua"))
            gagal_berturut = 99
        else:
            gagal_berturut += 1
            ringkasan.append((folder, akun_nama, status + " " + err))
            print("  >> kegagalan ke-%d berturut-turut" % gagal_berturut, flush=True)
            if "account_warned" in err:
                print("STOP: ada peringatan akun - semua otomasi berhenti hari ini.")
                print("Beri tanda # di depan", akun_nama, "di AKUN_ROTASI sampai dirilis manual.")
                gagal_berturut = 99
    print("=== RINGKASAN ===")
    for f, a, r in ringkasan:
        print(f, "@", a, ":", r)

if __name__ == "__main__":
    main()
