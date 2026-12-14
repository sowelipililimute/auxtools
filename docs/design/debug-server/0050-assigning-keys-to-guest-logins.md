# Assigning keys to guest logins

BYOND allows one client per key, disconnecting the first and handing its mob to the second when two
log in with the same key. Clients not signed in join as guests named `Guest-NUMBER` from a 32-bit
hash of their `computer_id`, so several guests from one computer get the same key and disconnect
each other. The debug library patches BYOND's guest key formatting call on demand so upcoming guest
logins get assigned keys instead.

## Intercepting BYOND's guest formatter

In BYOND's login function, a client sending `Guest` (or `Guest-` followed by letters and digits)
gets its key from `StringEditor::AddPrintf` with format `"Guest-%u"` (`"Guest-%lu"` on BYOND builds
515.1637–515.1642) and the hash, passed on the stack in C order (the string being built, the format,
and the hash). BYOND's binaries reference `"Guest-%u"` from four sites, and only the call in the
server's login function is patched (what the other three are for is not established). Linux builds
515.1637–515.1643 need their own signature because they keep frame pointers.

The resulting key passes BYOND's ordinary key check, which rejects keys longer than 30 characters
before any `|` (`|` splits off a gender suffix), with no letter or digit, or containing `<`, `>`,
`"`, `\`, or byte `0xFF`. At 31 characters the connection closes before `/client/New()` runs, and
`ckey` derives from the key as usual.

The replacement formatter (`formats_guest_key`) calls BYOND's own: when a key is waiting and BYOND's
format starts with `Guest-%`, it passes the key as the format with every `%` doubled so `AddPrintf`
copies it literally and ignores the number. Otherwise BYOND's format passes through unchanged.
Patching happens at the first key request rather than at world load, so a world nobody joins this
way is never modified. At world end the original call is restored, because the debug library can be
unloaded while the host process keeps running, and the next world patches again if any key was ever
requested.

## Queue order, reboots, and interface

A newly requested key goes to the front of the waiting keys (`give_next_guest`), so the most recent
request is given first, and each waiting key goes to one guest login. A signed-in client never
reaches the guest formatter and leaves the queue alone. At world end and on a reconnect request, the
waiting keys are refilled with every key ever requested in first-requested order. Because guests
from one computer report the same hash, the server cannot match returning clients to their previous
keys, so reissuing all of them keeps them distinct. Which client gets which key depends on login
order, and a key whose client has closed is still reissued to whoever logs in next.

Key validation is shared by the debug adapter and the debug library (`guest::unusable`), allowing
`%` because it is doubled before formatting. The feature is exposed only through the debug adapter,
not the CLI. VS Code's `joinAs` command generates a key in BYOND's guest form (`Guest-` and a random
32-bit number) so the world applies its normal guest handling while keeping each guest distinct.

## Applies to

- `auxtools-protocol/src/guest.rs`: `LONGEST_KEY`, `Unusable`, `unusable`
- `debug_server/src/guest_key.rs`: `give_next_guest`, `give_keys_again`, `take_the_call`,
  `give_the_call_back`, `formats_guest_key`, `KEYS`, `writing`
- `debug_server/src/server.rs`: `Server::handle_request`
- `auxtools/src/registry/linux.rs`: the `guest_key_formatter_call` recipes
- `auxtools/src/registry/windows.rs`: the `guest_key_formatter_call` recipe
- `auxtools-cli/src/adapter/join.rs`: `JoinArguments`, `Adapter::give_next_guest`, `Adapter::join`
- `editors/vscode/extension.js`: `joinAs`
