#!/bin/bash
# Makes the browsers of a single-use Linux machine look as on a computer that is in use, so they do not first
# ask about their terms.
for b in google-chrome microsoft-edge; do mkdir -p ~/.config/$b && touch ~/.config/$b/"First Run"; done
put() { sudo mkdir -p "$(dirname "$1")" && echo "$2" | sudo tee "$1" > /dev/null; }
put /etc/firefox/policies/policies.json '{"policies":{"SkipTermsOfUse":true,"DisableTelemetry":true,"OverrideFirstRunPage":"","DontCheckDefaultBrowser":true,"UserMessaging":{"SkipOnboarding":true}}}'
put /etc/opt/edge/policies/managed/used.json '{"HideFirstRunExperience":true}'
# Ubuntu only lets some programs build a sandbox of their own, and Edge does not start without one.
sudo sysctl -qw kernel.apparmor_restrict_unprivileged_userns=0 2> /dev/null || true
