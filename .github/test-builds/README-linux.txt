PuyoVS-rs test build for Linux (x86_64)

Start
  Extract the archive, open a terminal in the extracted folder and run:
      ./puyovs-client
  Keep the files together: the game looks for its content and fonts beside the
  program, and writes Settings.json and User/ there.

What your system needs
  - A distribution from about 2022 or newer (glibc 2.35, as in Ubuntu 22.04).
  - A Vulkan driver; the game does not run on OpenGL alone. On Debian and
    Ubuntu, for AMD and Intel graphics (or a software fallback, very slow):
        sudo apt install mesa-vulkan-drivers
    NVIDIA users need NVIDIA's own driver.
  - X11 or Wayland.

Gamepads
  Most desktop sessions let you use a gamepad straight away. To check, run
  ./pad-probe, press every button, then stop it with Ctrl+C. It also writes
  pad-probe.txt beside itself; send that file with a bug report.

  If the pad is not listed, your user may not be allowed to read it. Create
  /etc/udev/rules.d/70-gamepad.rules containing this one line:
      SUBSYSTEM=="input", KERNEL=="event*", ENV{ID_INPUT_JOYSTICK}=="1", TAG+="uaccess"
  Then run the two commands below, and unplug the pad and plug it in again:
      sudo udevadm control --reload-rules
      sudo udevadm trigger
