@echo off
chcp 936 >nul
echo ========================================================
echo  VanityForge 一键上传到 GitHub (https://github.com/seagullz4/VanityForge.git)
echo ========================================================
echo.

python upload_github.py --yes --noreply

if %errorlevel% neq 0 (
    echo.
    echo 上传未完成，请检查上方提示。
) else (
    echo.
    echo 上传成功！
)

pause
