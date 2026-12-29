"""Stands in for the desktop's window that asks where to keep a file, for the journey `made`.

    python3 apps/rune/e2e/fake-portal.py <dir> <ready file>

The app asks `org.freedesktop.portal.FileChooser` on the session bus, which the runner starts for this
journey alone. Every file is kept as `<dir>/<the name the app gave>`. What the app asked is noted in
`<dir>/asked.jsonl`. With a file `<dir>/say-no` the person closes the window.
"""

import json
import sys
from pathlib import Path

import dbus
import dbus.service
from dbus.mainloop.glib import DBusGMainLoop
from gi.repository import GLib

DESKTOP = "org.freedesktop.portal.Desktop"
PATH = "/org/freedesktop/portal/desktop"


class Request(dbus.service.Object):
    @dbus.service.signal("org.freedesktop.portal.Request", signature="ua{sv}")
    def Response(self, code, results):
        pass

    @dbus.service.method("org.freedesktop.portal.Request", in_signature="", out_signature="")
    def Close(self):
        pass


class Portal(dbus.service.Object):
    def __init__(self, bus, folder):
        super().__init__(bus, PATH)
        self.bus = bus
        self.folder = folder

    @dbus.service.method(
        "org.freedesktop.portal.FileChooser",
        in_signature="ssa{sv}",
        out_signature="o",
        sender_keyword="sender",
    )
    def SaveFile(self, _parent, title, options, sender=None):
        name = str(options.get("current_name", "no name"))
        with (self.folder / "asked.jsonl").open("a") as log:
            log.write(json.dumps({"title": str(title), "name": name}) + "\n")
        who = sender.lstrip(":").replace(".", "_")
        path = f"{PATH}/request/{who}/{options['handle_token']}"
        request = Request(self.bus, path)

        def answer():
            if (self.folder / "say-no").exists():
                request.Response(dbus.UInt32(1), dbus.Dictionary({}, signature="sv"))
            else:
                uri = (self.folder / name).as_uri()
                uris = dbus.Array([uri], signature="s", variant_level=1)
                request.Response(dbus.UInt32(0), dbus.Dictionary({"uris": uris}, signature="sv"))
            request.remove_from_connection()
            return False

        # A person takes a moment.
        GLib.timeout_add(400, answer)
        return dbus.ObjectPath(path)


def main():
    folder, ready = Path(sys.argv[1]).resolve(), Path(sys.argv[2])
    DBusGMainLoop(set_as_default=True)
    bus = dbus.SessionBus()
    name = dbus.service.BusName(DESKTOP, bus)
    portal = Portal(bus, folder)
    ready.write_text("ready\n")
    GLib.MainLoop().run()
    del name, portal


main()
