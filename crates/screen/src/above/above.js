// Runs inside KWin while ShioCore lies over a game. KWin alone decides the order of windows, so this must stand here.
// Before it comes a line with some names: PID is our program, CLASS the class of the game's windows, OTHERS the names of
// windows that have this class too and don't belong to the game, and APP the program that uses us. All in small letters.
let ours = null;
// The invisible window that lets the real mouse into the game (see glass.rs). It lies between the game and our picture.
let glass = null;
// The tiny window whose name tells us how the game's windows go along with the mouse (see follow.rs), and what it says.
// For the glass they only stand in a corner, and we learn where they belong. Null: they are at home.
let note = null;
let path = null;
// We hear of every movement of the mouse.
let follows = false;
// Windows that must not get the mouse meanwhile, because our picture hides them.
let lowered = [];

const name = w => String(w.resourceClass).toLowerCase();
const stranger = w => OTHERS.includes(String(w.resourceName).toLowerCase());
const kind = w => String(w).split("(")[0];
// Only a window of the X server can stand in our picture. Any other one would be gone behind it.
const drawn = w => kind(w) === "KWin::X11Window";
const HELPER = /^(fcitx|ibus|mozc|scim|uim)/;

// A program can lay a box over the whole desktop. KWin calls it by the name of the program's file.
const box = w => kind(w) === "KWin::LayerShellV1Window";
// What lies above a game in full screen when we are not there is wanted above the picture too: the loudness, and boxes
// of any program, such as one with the game's text. In KWin's numbers a panel has 3 or 4, and such a box 9 or 10.
const floats = w => w.onScreenDisplay || w.criticalNotification
    || (box(w) && (w.layer > 5 || (APP !== "" && name(w) === APP)));
// The picture over another game. If each of us wanted to be below the other one, KWin would listen to nobody.
const picture = w => box(w) && name(w) === name(ours);

function belongs(w) {
    for (let n = 0; w && n < 8; n++, w = w.transientFor) {
        if (drawn(w) && name(w) === CLASS && !stranger(w)) return true;
    }
    return false;
}

// The game's windows stand right under our picture, because the picture shows them itself. A list of suggestions only
// does it while the player types into the game. Boxes over the game stay above the picture.
function arrange(w) {
    if (!ours || w === ours || w === glass) return;
    const helps = !w.managed && HELPER.test(name(w)) && belongs(workspace.activeWindow);
    if (drawn(w)) {
        if (belongs(w) || helps) {
            if (glass) workspace.constrain(w, glass);
            workspace.constrain(w, ours);
        } else if (name(w) === CLASS) {
            // The script before this one did not know that it is a stranger.
            if (glass) workspace.unconstrain(w, glass);
            workspace.unconstrain(w, ours);
        }
    } else if (floats(w) && !picture(w)) {
        workspace.constrain(ours, w);
    }
}

// Our picture is only where the game is. Some games hang their window on a hidden one of a single dot.
function stay(w) {
    const hangs = w.transientFor && w.transientFor.width > 1;
    if (ours && w.managed && !hangs && belongs(w)) {
        ours.desktops = w.desktops;
        ours.activities = w.activities;
    }
}

// ---- going along with the mouse ----

// Our program tells us how in the name of a tiny window, because nothing else reaches a script so quickly.
function read(w) {
    const words = String(w.resourceName);
    goAlong(words.startsWith("{") ? JSON.parse(words) : null);
}

function goAlong(next) {
    const all = next ? next.windows.map(id => workspace.getClient(id)).filter(w => w) : [];
    if (!all.length) {
        if (path) goHome();
        return standStill();
    }
    const same = path && path.all[0] === all[0];
    path = Object.assign(next, { all: all, put: next.put || (same ? path.put : null) });
    raise(path.lift ? all[0] : null);
    if (!same) bringUp();
    listen(Boolean(path.place));
    if (path.at) goTo(path.at);
    if (follows) follow();
}

function standStill() {
    path = null;
    raise(null);
    listen(false);
}

// The mouse moves up to a thousand times a second. Nobody wakes us for that when it is not needed.
function listen(on) {
    if (follows === on) return;
    follows = on;
    if (on) workspace.cursorPosChanged.connect(follow);
    else workspace.cursorPosChanged.disconnect(follow);
}

// The mouse moved, and the game does not know it yet. Its window goes to where the dot that our picture shows under the
// pointer really lies under it. follow.rs calculates in the same way.
function follow() {
    if (path.stays) return;
    const mouse = workspace.cursorPos, now = path.all[0].clientGeometry;
    if (!fits(now)) return;
    const one = (at, n) => {
        const start = path.place[n], long = path.long[n], own = path.own[n];
        const first = Math.ceil(start - 0.5), last = Math.ceil(start + long - 0.5) - 1;
        const on = Math.max(Math.min(Math.floor(at * path.times), last), first);
        return on - Math.max(Math.min(Math.floor((on + 0.5 - start) * own / long), own - 1), 0) - path.cut[n];
    };
    move(one(mouse.x, 0) / path.times - now.x, one(mouse.y, 1) / path.times - now.y);
}

// A place of the game's window, in dots of the X server.
function goTo(at) {
    const now = path.all[0].clientGeometry;
    if (fits(now)) move(at[0] / path.times - now.x, at[1] / path.times - now.y);
}

// A game that goes to full screen by itself, or gets another size, stands right already. Our program tells us new numbers
// a moment later.
function fits(now) {
    const size = path.size, times = path.times;
    return !size || (Math.abs(now.width * times - size[0]) < 1.5 && Math.abs(now.height * times - size[1]) < 1.5);
}

// All of them together, so they always stand as our picture shows them.
function move(x, y) {
    if (Math.abs(x) < 0.01 && Math.abs(y) < 0.01) return;
    for (const w of path.all) {
        const at = w.frameGeometry;
        w.frameGeometry = { x: at.x + x, y: at.y + y, width: at.width, height: at.height };
    }
    const now = path.all[0].clientGeometry;
    path.put = { x: now.x, y: now.y };
}

function goHome() {
    const now = path.all[0].clientGeometry;
    // Somebody else moved it meanwhile, so it belongs there.
    if (!path.put || !fits(now) || Math.abs(path.put.x - now.x) > 0.01 || Math.abs(path.put.y - now.y) > 0.01) return;
    move(path.home[0] / path.times - now.x, path.home[1] / path.times - now.y);
}

// If a window has the keyboard, but another one came up after it, as our picture did, KWin tells it with the next click
// that it has the keyboard. Wine waits then until nobody holds the mouse any more, and just before that click we may do
// it (see knows.rs). So the game's window comes up again now, as it would with the click.
function bringUp() {
    if (path && path.place && workspace.activeWindow === path.all[0]) workspace.raiseWindow(path.all[0]);
}

// In full screen our picture hides everything, also a panel. The game's window has to stand above that, or a click on
// the picture would go there. Null: that is over.
let raised = null;
function raise(w) {
    if (raised === w) return;
    if (raised) lowered.forEach(low => workspace.unconstrain(low, raised));
    lowered = [];
    raised = w;
    if (raised) workspace.windowList().forEach(lower);
}
function lower(w) {
    if (!raised || w === panel || w === ours || w === glass || belongs(w) || floats(w) || w.layer <= raised.layer) return;
    // Menus and hints come and go, and nobody sees them behind our picture.
    if (drawn(w) && !w.managed) return;
    workspace.constrain(w, raised);
    lowered.push(w);
}

// ---- a menu over the whole desktop ----

// Some menus lie over everything, also over the panel. A click on the panel then only closes the menu. The game is in
// front again at once, and our picture would hide the panel before the player can click a second time. So the panel
// stays above it until the mouse leaves the panel.
let menu = null;
let panel = null;

const inside = (at, g) => at.x >= g.x && at.y >= g.y && at.x < g.x + g.width && at.y < g.y + g.height;

function inFront(w) {
    // Between two windows there can be a moment with none.
    if (!w) return;
    const hid = menu;
    menu = box(w) && w.layer > 5 && !picture(w) ? { on: w.frameGeometry } : null;
    if (!hid || !belongs(w) || !inside(workspace.cursorPos, hid.on)) return;
    keep(workspace.windowList().find(p => p.dock && !p.hidden && inside(workspace.cursorPos, p.frameGeometry)));
}

function keep(w) {
    if (!w || !ours || panel) return;
    panel = w;
    if (lowered.includes(w)) {
        lowered = lowered.filter(low => low !== w);
        workspace.unconstrain(w, raised);
    }
    workspace.constrain(ours, w);
    workspace.cursorPosChanged.connect(leave);
}

// The small pictures and menus that a panel opens belong to it.
function leave() {
    const mouse = workspace.cursorPos;
    if (inside(mouse, panel.frameGeometry)) return;
    if (!workspace.windowList().some(w => w.transientFor === panel && inside(mouse, w.frameGeometry))) lower(letGo());
}

function letGo() {
    const w = panel;
    panel = null;
    workspace.cursorPosChanged.disconnect(leave);
    if (ours) workspace.unconstrain(ours, w);
    return w;
}

function gone(w) {
    if (panel && (w === panel || w === ours)) letGo();
    lowered = lowered.filter(low => low !== w);
    if (raised === w) [raised, lowered] = [null, []];
    if (path && path.all[0] === w) standStill();
    if (path) path.all = path.all.filter(other => other !== w);
}

function arrangeAll() {
    if (ours && glass) workspace.constrain(glass, ours);
    workspace.windowList().forEach(arrange);
}

function take(w) {
    if (w.pid === PID && box(w)) {
        ours = w;
        arrangeAll();
        workspace.windowList().forEach(stay);
        bringUp();
        return;
    }
    if (drawn(w) && name(w) === "shiocore-glass-" + PID) {
        glass = w;
        arrangeAll();
        return;
    }
    if (drawn(w) && name(w) === "shiocore-note-" + PID) {
        note = w;
        w.windowClassChanged.connect(() => read(w));
        read(w);
        return;
    }
    if (w.managed) {
        w.desktopsChanged.connect(() => stay(w));
        w.activitiesChanged.connect(() => stay(w));
    }
    arrange(w);
    lower(w);
}

workspace.windowActivated.connect(inFront);
workspace.windowAdded.connect(take);
workspace.windowRemoved.connect(w => {
    gone(w);
    if (w === note) {
        // Our program ended, whatever the reason. If it crashed, the game's window is not at home yet.
        note = null;
        goAlong(null);
    }
    if (w === glass) {
        // KWin keeps it in its order for a while, and only looks at the order again when something else changes. So our
        // picture would stay above everything, where the glass was.
        if (ours) workspace.unconstrain(glass, ours);
        glass = null;
    }
    if (w === ours) ours = null;
});
workspace.windowList().forEach(take);
