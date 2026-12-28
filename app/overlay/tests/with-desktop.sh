#!/bin/sh
# Runs a command on an empty X11 screen, with a window manager and a compositor,
# without which nothing is transparent. Give it a screen with xvfb-run.
openbox &
manager=$!
picom --backend xrender --config /dev/null &
compositor=$!
trap 'kill $manager $compositor' EXIT
sleep 1
"$@"
