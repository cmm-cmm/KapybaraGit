@echo off
setlocal
rem Kapybara Git opens the Git repo of the folder run.bat was started from.
set "KAPYGIT_START_DIR=%CD%"
pushd "%~dp0"
if errorlevel 1 exit /b 1

for %%T in (node git) do (
  where %%T >nul 2>&1
  if errorlevel 1 (
    echo ERROR: %%T is missing from PATH. Install Node.js 22.18+ and Git 2.38.2+.
    goto failed
  )
)

echo Starting Kapybara Git...
node bin\kapygit.js --color %*
set "runExit=%errorlevel%"
goto finish

:failed
set "runExit=1"

:finish
if not "%runExit%"=="0" (
  echo.
  echo Kapybara Git could not finish normally. Review the errors above.
  pause
)
popd
exit /b %runExit%
