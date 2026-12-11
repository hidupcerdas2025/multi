@echo off
cd /d "%~dp0"
py --version >nul 2>&1
if %errorlevel%==0 (
  py batch-flow.py %*
) else (
  python --version >nul 2>&1
  if %errorlevel%==0 (
    python batch-flow.py %*
  ) else (
    echo Python 3 belum terpasang di PC ini.
    echo Unduh dari https://www.python.org/downloads/ lalu pasang,
    echo dan saat memasang centang "Add python.exe to PATH".
    echo Sesudah itu klik dua kali JALANKAN.bat lagi.
  )
)
pause
