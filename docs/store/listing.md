# Microsoft Store listing (English, United States)

Text for Partner Center → Ping Tray Monitor → Store listings → English (United States).
Screenshots: `stats.png` and `settings.png` in this folder (1904×1072).

## Description

Ping Tray Monitor puts your current ping right in the notification area. Its tray icon is the latest round-trip time to a host you choose, in milliseconds, so you can see at a glance whether your connection is healthy, without opening anything.

The number is drawn in the taskbar's own font and colour, and shifts towards red as latency climbs: normal up to 50 ms, fully red at 200 ms. A × means the last ping timed out.

Click the icon to open the Stats window: the current, average, minimum and maximum ping and packet loss, over a live chart of latency and packet loss for the last 12 hours. Hover over the icon for a quick summary of the last 60 pings.

On the Settings tab you choose the host to ping (any host name or IPv4 address), how often to ping it (from a quarter of a second to an hour), the icon's font and weight, and whether Ping Tray Monitor starts when you sign in.

Ping Tray Monitor uses the standard Windows ping (ICMP echo), needs no administrator rights, and keeps its history in memory only. It collects no personal information and sends nothing anywhere except the pings themselves. It's open source: https://github.com/TylerDM/ping-monitor

## What's new in this version

First Microsoft Store release.

## Product features

- Your current ping as the tray icon, updated live
- Turns red as latency rises; shows timeouts and errors
- Stats window with average, minimum, maximum and packet loss
- 12-hour chart of latency and packet loss
- Ping any host name or IPv4 address, as often as every 250 ms
- Choose the icon's font and weight
- Starts at sign-in (you can turn this off)
- Follows light and dark mode, with Windows 11's Mica look

## Short description

Your current ping as a live tray icon, with stats and a 12-hour latency chart.

## Search terms

ping, latency, network monitor, tray, internet connection

## Copyright and trademark info

© 2026 Tyler M

## Privacy policy (Properties → Privacy policy → Provide privacy policy text)

Partner Center requires one because the package declares `internetClient`.

> Ping Tray Monitor privacy policy
>
> Ping Tray Monitor does not collect, store or share any personal information.
>
> What the app sends over the network: ICMP echo requests ("pings") to the host you choose in Settings, at the interval you choose. Those requests contain no information about you. The Microsoft Store version makes no other network connections.
>
> What the app stores: your settings (the host, ping interval, icon font and weight) in a file on your PC, and the last 12 hours of ping results in memory only, which are discarded when the app exits. Nothing is sent to the developer or to any third party.
>
> The app has no accounts, analytics, advertising or tracking.
>
> Questions: https://github.com/TylerDM/ping-monitor/issues

## Restricted capability justification (runFullTrust)

Ping Tray Monitor is a desktop (Win32) tray application written in Rust. It needs runFullTrust to run as a desktop app: it shows a notification-area icon, sends ICMP echo requests through the Windows IP Helper API (IcmpSendEcho), and opens a WinUI 3 window. It doesn't ask for administrator rights.
