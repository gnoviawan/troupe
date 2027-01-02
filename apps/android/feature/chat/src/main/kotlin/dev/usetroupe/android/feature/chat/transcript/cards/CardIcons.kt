package dev.usetroupe.android.feature.chat.transcript.cards

import androidx.compose.ui.graphics.vector.ImageVector
import dev.usetroupe.android.core.design.TroupeIcons

/*
 * The icons a program names, by Lucide's names, from the app's own set. A name the app has no
 * drawing for is a neutral dot, so a row of them still lines up.
 */

/** `MapPin`, `map_pin` and `map pin` all name `map-pin`. */
internal fun iconName(written: String): String {
    val out = StringBuilder(written.length + 4)
    var before = ' '
    for (c in written.trim()) {
        val letter = c in 'a'..'z' || c in 'A'..'Z' || c in '0'..'9'
        val starts = (c in 'A'..'Z' && before.isLetterOrDigit() && before !in 'A'..'Z') || (c in '0'..'9' && before.isLetter())
        if ((starts || !letter) && !out.endsWith('-')) out.append('-')
        if (letter) out.append(c.lowercaseChar())
        before = c
    }
    return out.trim('-').toString()
}

/** The icon [written] names, null for no name. */
internal fun cardIcon(written: String): ImageVector? =
    if (written.isBlank()) null else Icons[iconName(written)] ?: TroupeIcons.CircleDot

/** Whether the app has a drawing for the name [written]. */
internal fun hasIcon(written: String): Boolean = iconName(written) in Icons

private val Icons: Map<String, ImageVector> by lazy {
    buildMap {
        fun add(icon: ImageVector, vararg names: String) = names.forEach { put(it, icon) }
        with(TroupeIcons) {
            add(Search, "search")
            add(Home, "home", "house")
            add(Settings, "settings", "cog")
            add(Download, "download")
            add(Upload, "upload")
            add(User, "user", "circle-user", "user-round", "users", "person")
            add(X, "x", "close")
            add(Plus, "plus", "circle-plus", "square-plus")
            add(Minus, "minus")
            add(Check, "check", "check-check")
            add(CircleCheck, "circle-check", "check-circle", "check-circle-2", "circle-check-big", "square-check", "badge-check")
            add(Eye, "eye")
            add(EyeOff, "eye-off")
            add(Grid3X3, "grid-3-x-3", "grid", "layout-grid", "layout-dashboard", "table")
            add(MessageSquare, "message-square", "message-circle", "messages-square")
            add(Info, "info")
            add(Sliders, "sliders", "sliders-horizontal", "settings-2", "filter")
            add(Bookmark, "bookmark")
            add(Trash2, "trash-2", "trash")
            add(Save, "save")
            add(VideoIcon, "video", "film")
            add(FileText, "file-text", "scroll-text", "newspaper")
            add(Globe, "globe", "earth", "languages")
            add(MoreHorizontal, "more-horizontal", "ellipsis")
            add(ZoomIn, "zoom-in")
            add(ZoomOut, "zoom-out")
            add(Undo2, "undo-2", "undo")
            add(Redo2, "redo-2", "redo")
            add(ArrowLeft, "arrow-left")
            add(ArrowRight, "arrow-right")
            add(ArrowUp, "arrow-up", "trending-up")
            add(ArrowDown, "arrow-down", "trending-down")
            add(ArrowRightLeft, "arrow-right-left", "arrow-left-right")
            add(AlertCircle, "alert-circle", "circle-alert")
            add(AlertTriangle, "alert-triangle", "triangle-alert")
            add(Archive, "archive", "box", "package")
            add(Bell, "bell")
            add(Bot, "bot")
            add(Braces, "braces")
            add(Brain, "brain")
            add(Bug, "bug")
            add(Calendar, "calendar", "calendar-days")
            add(CalendarClock, "calendar-clock")
            add(Camera, "camera")
            add(ChevronDown, "chevron-down")
            add(ChevronLeft, "chevron-left")
            add(ChevronRight, "chevron-right")
            add(ChevronUp, "chevron-up")
            add(Circle, "circle")
            add(CircleDashed, "circle-dashed")
            add(CircleMinus, "circle-minus")
            add(Clipboard, "clipboard", "clipboard-list", "clipboard-check")
            add(Clock, "clock", "alarm-clock", "timer", "clock-3")
            add(Code2, "code-2", "code", "code-xml")
            add(Copy, "copy")
            add(Cpu, "cpu")
            add(ExternalLink, "external-link", "arrow-up-right", "square-arrow-out-up-right")
            add(Edit, "edit", "pencil", "square-pen", "pen", "pen-line")
            add(File, "file")
            add(FileCode, "file-code")
            add(FilePlus, "file-plus")
            add(Files, "files")
            add(Folder, "folder")
            add(FolderOpen, "folder-open")
            add(GitBranch, "git-branch")
            add(GitCommit, "git-commit", "git-commit-horizontal")
            add(GitMerge, "git-merge")
            add(GitPullRequest, "git-pull-request")
            add(Github, "github")
            add(Hand, "hand")
            add(Hash, "hash")
            add(HelpCircle, "help-circle", "circle-help", "circle-question-mark")
            add(History, "history")
            add(Hourglass, "hourglass")
            add(ImageIcon, "image", "images")
            add(KeyRound, "key-round", "key")
            add(Keyboard, "keyboard")
            add(Layers, "layers")
            add(Link2, "link-2", "link")
            add(BlockQuote, "quote")
            add(List, "list")
            add(ListChecks, "list-checks", "list-todo")
            add(LoaderCircle, "loader-circle", "loader", "loader-2")
            add(Lock, "lock")
            add(Maps, "map", "map-pin", "navigation")
            add(Maximize2, "maximize-2", "maximize", "expand")
            add(Minimize2, "minimize-2", "minimize")
            add(Menu, "menu")
            add(Monitor, "monitor", "laptop")
            add(Music2Icon, "music", "music-2", "music-4")
            add(Network, "network")
            add(Palette, "palette")
            add(Paperclip, "paperclip")
            add(Pause, "pause", "circle-pause")
            add(Pin, "pin")
            add(Plug, "plug")
            add(RefreshCw, "refresh-cw")
            add(RefreshCcw, "refresh-ccw")
            add(Repeat, "repeat")
            add(RotateCcw, "rotate-ccw")
            add(RotateCw, "rotate-cw")
            add(Ruler, "ruler")
            add(Scissors, "scissors")
            add(Server, "server", "database", "hard-drive")
            add(Share, "share", "share-2")
            add(ShieldAlert, "shield-alert")
            add(ShieldCheck, "shield-check", "shield")
            add(Shuffle, "shuffle")
            add(Skull, "skull")
            add(Smartphone, "smartphone", "phone")
            add(Sparkles, "sparkles", "sparkle", "party-popper")
            add(Square, "square")
            add(Star, "star")
            add(Tag, "tag", "tags")
            add(Terminal, "terminal")
            add(Type, "type")
            add(Unlink, "unlink")
            add(Wifi, "wifi")
            add(WifiOff, "wifi-off")
            add(CloudOff, "cloud-off")
            add(Wrench, "wrench", "hammer")
            add(XCircle, "x-circle", "circle-x")
            add(Zap, "zap")
        }
    }
}
