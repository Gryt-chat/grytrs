# iPhone update test

Updates the React Native app to this one on a simulator, with data the real old app made, and checks what has to be true afterwards. It asks the servers who they see and reads the message archive with `read_archives`, never the screen.

You need a simulator with a name that starts with `Gryt`, and the two apps signed for the same team. It gets erased on every run. Everything is made up and stays on loopback.

```sh
export SIM_NAME="Gryt update test"
export OLD_APP=/path/to/Gryt.app        # the old app, a debug build for the simulator
export MOBILE_DIR=/path/to/mobile       # the same version's checkout, installed: Metro serves the app's code
export UPDATE_TEST_DIR=/tmp/update-test # the phone, the servers and the apps, never in git

cargo build -p gryt-server
cargo build -p gryt-core --example mls_echo_bot
cargo build -p gryt-session --example read_archives

./old-phone.sh                 # once: Kari, two servers, three friends, 280 encrypted messages
PHONE=account ./old-phone.sh   # the same, signed in to a made-up account service
./build.sh "$UPDATE_TEST_DIR"  # this app, after every change
./run.sh                       # every scenario, or name them: ./run.sh plain killed
PHONE=account ./run.sh
```

`old-phone.sh` runs the old app's own functions over Metro's debugger, so what's stored is what that app stores. `run.sh` puts that phone and its servers back before each scenario.

| Scenario | What happens |
|---|---|
| `plain` | the update, two restarts, then friends who were offline write |
| `between` | a friend writes after the old app was last open and before the update |
| `twice` | the import runs a second time |
| `offline` | one server, then every server, is down at the first launch |
| `write` | a message waits in this app for a friend who's online and one who isn't |
| `both` | a friend has updated too, and writes |
| `back` | the old app is put back over this one |
| `hurried` | three starts within a minute, with the server's ordinary limits on |
| `killed` | the app is killed at ten or more moments of the first launch, most of them the instant a file of the import is written |
| `signed_out` | the account service is down at the first launch (`PHONE=account`) |

It exits with 1 if anything is red. The old app's simulator build has to carry this app's team in its entitlements, or the two can't read each other's keychain.
