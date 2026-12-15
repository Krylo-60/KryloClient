# 1-Click Update Script for Krylo Client (Cloud Build)
# Pulls the latest Polyfrost/OneLauncher changes, keeps all Krylo Client branding,
# and pushes to your GitHub repo so GitHub Actions builds the new KryloClient.exe.
$ErrorActionPreference = "Stop"

Set-Location $PSScriptRoot

Write-Host "Fetching latest Polyfrost/OneLauncher updates..." -ForegroundColor Cyan
git fetch upstream main

Write-Host "Merging upstream updates into krylo-client branch..." -ForegroundColor Cyan
git merge upstream/main --no-edit

Write-Host "Pushing to your GitHub repo (triggers cloud build)..." -ForegroundColor Cyan
git push origin krylo-client

Write-Host "Done! Check the Actions tab in your GitHub repo to download the updated KryloClient.exe." -ForegroundColor Green
