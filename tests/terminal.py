"""Run against a built executable on Unix with python3 tests/terminal.py."""

import fcntl
import os
from pathlib import Path
import pty
import select
import signal
import struct
import sys
import tempfile
import termios
import time
import unittest

BINARY = sys.argv.pop(1) if len(sys.argv) > 1 else "target/debug/discord-tui"
# Finish a paste at the end of Crossterm's 1024-byte Unix input buffer.
# A following stop event must be read without another keystroke to wake it.
FULL_PASTE = b"\x1b[200~" + b"x" * 1012 + b"\x1b[201~"


class TerminalTest(unittest.TestCase):
    def setUp(self):
        directory = tempfile.TemporaryDirectory()
        self.addCleanup(directory.cleanup)
        self.home = Path(directory.name)

    def start(self, *args, invalid_token=False):
        master, slave = pty.openpty()
        self.addCleanup(os.close, master)
        self.addCleanup(os.close, slave)
        self.master = master
        self.slave = slave
        self.saved = termios.tcgetattr(slave)
        self.resize(120, 34)
        self.output = b""
        self.pid = os.fork()
        if self.pid == 0:
            os.setsid()
            fcntl.ioctl(slave, termios.TIOCSCTTY, 0)
            for file in (0, 1, 2):
                os.dup2(slave, file)
            os.close(master)
            os.close(slave)
            os.environ.pop("DISCORD_BOT_TOKEN", None)
            if invalid_token:
                os.environ["DISCORD_BOT_TOKEN"] = "bad synthetic value"
            os.environ["TERM"] = "xterm-256color"
            os.environ["XDG_CONFIG_HOME"] = str(self.home)
            os.environ["XDG_DATA_HOME"] = str(self.home)
            os.execv(BINARY, [BINARY, *args])
        self.addCleanup(self.stop_if_running)

    def resize(self, columns, rows):
        fcntl.ioctl(self.slave, termios.TIOCSWINSZ, struct.pack("HHHH", rows, columns, 0, 0))

    def stop_if_running(self):
        if self.pid:
            os.kill(self.pid, signal.SIGKILL)
            os.waitpid(self.pid, 0)
            self.pid = None

    def wait(self, pattern):
        deadline = time.monotonic() + 8
        while pattern not in self.output:
            if time.monotonic() > deadline:
                self.fail(f"No {pattern} in terminal. Tail {self.output[-250:]!r}")
            if select.select([self.master], [], [], 0.1)[0]:
                self.output += os.read(self.master, 65536)

    def finish(self, success=True):
        self.wait(b"\x1b[?1049l")
        _, status = os.waitpid(self.pid, 0)
        self.pid = None
        self.assertEqual(status == 0, success)
        self.assertIn(b"\x1b[?25h", self.output)
        self.assertEqual(termios.tcgetattr(self.slave), self.saved)

    def test_startup_failure_restores_shell(self):
        self.start("--no-voice", invalid_token=True)
        self.finish(success=False)
        self.assertNotIn(b"bad synthetic", self.output)

    def test_ctrl_c_restores_shell(self):
        self.start("--demo", "--no-voice")
        self.wait(b"Ctrl+C")
        self.assertFalse(termios.tcgetattr(self.slave)[3] & termios.ICANON)
        os.write(self.master, b"\x03")
        self.finish()

    def test_quit_after_a_full_input_buffer(self):
        self.start("--demo")
        self.wait(b"Ctrl+C")
        os.write(self.master, FULL_PASTE + b"\x03")
        self.finish()

    def test_partial_keyboard_response_cannot_block_startup_or_exit(self):
        self.start("--demo")
        self.wait(b"\x1b[?1049h")
        # A terminal or multiplexer can report keyboard flags without
        # ever returning primary device attributes.
        os.write(self.master, b"\x1b[?0u")
        self.wait(b"general")
        os.write(self.master, b"\x03")
        self.finish()

    def test_demo_sends_and_opens_help(self):
        self.start("--demo")
        self.wait(b"general")
        os.write(self.master, b"iSample\r\x1b")
        self.wait(b"Sample")
        os.write(self.master, b"?")
        self.wait(b"Shortcuts")
        os.write(self.master, b"\x03")
        self.finish()

    def test_demo_settings_and_new_dm_do_not_survive_restart(self):
        config = self.home / "preferences.toml"
        original = Path("examples/config.toml").read_bytes()
        config.write_bytes(original)
        modified = config.stat().st_mtime_ns
        down = b"\x1b[B"
        for restart in (False, True):
            self.start("--demo", "--config", str(config), invalid_token=True)
            self.wait(b"general")
            self.assertNotIn(b"bad synthetic", self.output)
            if not restart:
                os.write(self.master, b"d123456\r")
                self.wait(b"Forget DM")
            os.write(self.master, b"\x1bOQ")  # F2
            self.wait(b"Save for this session")
            self.wait(b"24h")
            if not restart:
                os.write(self.master, down * 3 + b"\r" + down * 4 + b"\r")
                self.wait(b"Demo settings applied for this session")
            self.output = b""
            os.write(self.master, b"\r" if restart else b"\x1b[20~")
            self.wait(b"Input device")
            self.wait(b"70%")
            if not restart:
                # Change the input gain, save, then reopen F9 to verify it.
                self.output = b""
                os.write(self.master, down + b"\x1b[C" + down * 6 + b"\r\x1b[20~")
                self.wait(b"Input device")
                self.wait(b"75%")
            os.write(self.master, b"\x03")
            self.finish()
            self.assertEqual(config.read_bytes(), original)
            self.assertEqual(config.stat().st_mtime_ns, modified)
            self.assertEqual(list(self.home.iterdir()), [config])

    def test_demo_switches_conversations_and_opens_audio_settings(self):
        self.start("--demo")
        self.wait(b"general")
        os.write(self.master, b"\x0bLounge\r")
        self.wait(b"Join voice")
        os.write(self.master, b"\x1b[Z\r")
        self.wait(b"Voice connected")
        os.write(self.master, b"\x1b[20~")
        self.wait(b"Input device")
        os.write(self.master, b"\x1b[18~")
        self.wait(b"Voice disconnected")
        os.write(self.master, b"\x03")
        self.finish()

    def join_voice(self):
        self.start("--demo", "--guild", "1", "--channel", "108")
        self.wait(b"Lounge")
        os.write(self.master, b"\x1b[Z\r")
        self.wait(b"Voice connected")

    def test_enhanced_release_and_focus_loss(self):
        self.join_voice()
        self.assertIn(b"\x1b[>3u", self.output)
        os.write(self.master, b"\x1b[O\x1b[I\x1b[15~\x1b[19;1:1~\x1b[19;1:3~")
        self.wait(b"Hold unavailable")
        self.assertNotIn(b"Speaking", self.output)
        os.write(self.master, b"\x1b[19;1:1~")
        self.wait(b"Speaking")
        self.output = b""
        os.write(self.master, b"\x1b[19;1:3~")
        self.wait(b"Talk")
        self.output = b""
        os.write(self.master, b"\x1b[19;1:1~")
        self.wait(b"Speaking")
        self.output = b""
        os.write(self.master, b"\x1b[O")
        self.wait(b"Muted")
        os.write(self.master, b"\x03")
        self.finish()
        self.assertIn(b"\x1b[<1u", self.output)

    def test_talk_release_after_a_full_input_buffer(self):
        self.join_voice()
        press = b"\x1b[19;1:1~"
        release = b"\x1b[19;1:3~"
        os.write(self.master, b"\x1b[O\x1b[I\x1b[15~" + press + release + press)
        self.wait(b"Speaking")
        self.output = b""
        os.write(self.master, FULL_PASTE + release)
        self.wait(b"Talk")
        os.write(self.master, b"\x03")
        self.finish()

    def test_terminal_sending_only_f8_presses_cannot_talk(self):
        self.join_voice()
        self.assertIn(b"\x1b[>3u", self.output)
        # This terminal ignores the request and sends only an ordinary F8 press.
        os.write(self.master, b"\x1b[O\x1b[I\x1b[15~\x1b[19~?")
        self.wait(b"Shortcuts")
        self.assertNotIn(b"Speaking", self.output)
        self.assertIn(b"Hold unavailable", self.output)
        os.write(self.master, b"\x03")
        self.finish()
        self.assertIn(b"\x1b[<1u", self.output)

    def test_button_release_outside_and_disabled_keyboard(self):
        self.join_voice()
        os.write(self.master, b"\x1b[O\x1b[I\x1b[<0;14;28m\x1b[15~\x1b[19~")
        self.wait(b"Hold unavailable")
        self.assertNotIn(b"Speaking", self.output)
        os.write(self.master, b"\x1b[<0;14;28M")
        self.wait(b"Speaking")
        self.output = b""
        os.write(self.master, b"\x1b[<0;95;8m")
        self.wait(b"Talk")
        os.write(self.master, b"\x03")
        self.finish()

    def test_voice_unavailable_still_allows_chat(self):
        self.start("--demo", "--no-voice")
        self.wait(b"general")
        os.write(self.master, b"\x1b[20~")
        self.wait(b"Voice disabled")
        os.write(self.master, b"iStill online\r")
        self.wait(b"Still")
        os.write(self.master, b"\x03")
        self.finish()

    def test_termination_restores_shell(self):
        self.start("--demo")
        self.wait(b"Ctrl+C")
        os.kill(self.pid, signal.SIGTERM)
        self.finish()

    def test_prompt_is_masked_and_cancellable(self):
        self.start("--no-voice")
        self.wait(b"token")
        os.write(self.master, b"synthetic-example")
        self.wait(b"*")
        os.write(self.master, b"\x03")
        self.finish()
        self.assertNotIn(b"synthetic", self.output)

    def test_hangup_during_masked_login_restores_echo(self):
        self.start("--no-voice")
        self.wait(b"token")
        os.write(self.master, b"\x1b[200~synthetic-example\x1b[201~")
        self.wait(b"****")
        self.assertFalse(termios.tcgetattr(self.slave)[3] & termios.ECHO)
        os.kill(self.pid, signal.SIGHUP)
        self.finish()
        self.assertNotIn(b"synthetic", self.output)

    def test_resize_across_breakpoints_and_back(self):
        self.start("--demo")
        self.wait(b"general")
        self.output = b""
        self.resize(59, 14)
        self.wait(b"Resize")
        self.output = b""
        self.resize(60, 14)
        self.wait(b"general")
        self.output = b""
        self.resize(120, 34)
        self.wait(b"MEMBERS")
        os.write(self.master, b"\x03")
        self.finish()


if __name__ == "__main__":
    unittest.main()
