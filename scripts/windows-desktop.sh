#!/bin/bash
# Gives a fresh Windows machine what a used one has: a normal screen, and a browser that has been opened before.
powershell -NoProfile -ExecutionPolicy Bypass -File "$(dirname "$0")/windows-size.ps1" 1600 900
for policy in BrowserSignin DefaultBrowserSettingEnabled PromotionalTabsEnabled MetricsReportingEnabled; do
  reg add 'HKLM\Software\Policies\Google\Chrome' //v $policy //t REG_DWORD //d 0 //f > /dev/null
done
for policy in HideFirstRunExperience; do
  reg add 'HKLM\Software\Policies\Microsoft\Edge' //v $policy //t REG_DWORD //d 1 //f > /dev/null
done
reg add 'HKLM\Software\Policies\Mozilla\Firefox' //v DontCheckDefaultBrowser //t REG_DWORD //d 1 //f > /dev/null
reg add 'HKLM\Software\Policies\Mozilla\Firefox' //v OverrideFirstRunPage //t REG_SZ //d "" //f > /dev/null
reg add 'HKLM\Software\Policies\Mozilla\Firefox\UserMessaging' //v SkipOnboarding //t REG_DWORD //d 1 //f > /dev/null
reg add 'HKLM\Software\Policies\Mozilla\Firefox' //v SkipTermsOfUse //t REG_DWORD //d 1 //f > /dev/null
# Windows 11 asks a new user all kinds of things in front of everything else.
reg add 'HKCU\Software\Microsoft\Windows\CurrentVersion\UserProfileEngagement' //v ScoobeSystemSettingEnabled //t REG_DWORD //d 0 //f > /dev/null
reg add 'HKLM\Software\Policies\Microsoft\Windows\OOBE' //v DisablePrivacyExperience //t REG_DWORD //d 1 //f > /dev/null
taskkill //F //IM WWAHost.exe //IM wsl.exe > /dev/null 2>&1 || true
