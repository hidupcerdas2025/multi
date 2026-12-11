@echo off
cd /d %~dp0
py batch-flow.py %*
if errorlevel 1 python batch-flow.py %*
pause
