import {
  AlertCircleIcon,
  AlignLeftIcon,
  ArchiveIcon,
  ArchiveRestoreIcon,
  ArrowDown02Icon,
  ArrowDownLeft02Icon,
  ArrowExpandIcon,
  ArrowLeft02Icon,
  ArrowLeftRightIcon,
  ArrowRight02Icon,
  ArrowUp02Icon,
  AtIcon,
  BanknoteIcon,
  BellIcon,
  Bookmark02Icon,
  BotIcon,
  BracesIcon,
  BrainIcon,
  Bug01Icon,
  Calendar01Icon,
  CalendarClockIcon,
  CalendarXIcon,
  Camera01Icon,
  CancelCircleIcon,
  CanvasIcon,
  CaseSensitiveIcon,
  Chat01Icon,
  ChatEdit01Icon,
  CheckIcon,
  CheckmarkCircle02Icon,
  ChevronDownIcon as ChevronDownIconData,
  ChevronLeftIcon,
  ChevronRightIcon,
  ChevronsDownUpIcon,
  ChevronsLeftIcon,
  ChevronsRightIcon,
  ChevronUpIcon,
  CircleArrowUp02Icon,
  CircleCheckIcon,
  CircleDashedIcon,
  CircleDotIcon,
  CircleIcon,
  CircleMinusIcon,
  ClipboardIcon,
  ClipboardPasteIcon,
  Clock01Icon,
  CodeIcon,
  Comment01Icon,
  CompassIcon,
  ComputerPhoneSyncIcon,
  ComputerTerminal01Icon,
  CopyIcon,
  CopyXIcon,
  CpuIcon,
  CropIcon,
  Cursor01Icon,
  Delete01Icon,
  DotIcon,
  Download01Icon,
  Edit01Icon,
  ExternalLinkIcon,
  EyeIcon,
  EyeOffIcon,
  File02Icon,
  FileCodeIcon,
  FileDiffIcon,
  FileEditIcon,
  FilePlusIcon,
  FileQuestionMarkIcon,
  Files01Icon,
  FileTextIcon as FileTextIconData,
  Folder01Icon,
  Folder02Icon,
  FolderEditIcon,
  FolderGit2Icon,
  FolderInputIcon,
  FolderKanbanIcon,
  FolderOpenIcon,
  FolderPlusIcon,
  GitBranchIcon,
  GitCommitHorizontalIcon,
  Github01Icon,
  GitMergeIcon,
  GitPullRequestClosedIcon,
  GitPullRequestDraftIcon,
  GitPullRequestIcon,
  Globe02Icon,
  Grid3X3Icon,
  GripVerticalIcon,
  HandIcon,
  HashIcon,
  HelpCircleIcon,
  HistoryIcon,
  Home01Icon,
  HourglassIcon,
  Idea01Icon,
  Image02Icon,
  InboxIcon,
  InformationCircleIcon,
  KeyboardIcon,
  KeyRoundIcon,
  KeySquareIcon,
  Layers01Icon,
  Layout2ColumnIcon,
  Layout3ColumnIcon,
  LeftToRightBlockQuoteIcon,
  Link01Icon,
  ListChecksIcon,
  ListIcon,
  LoaderCircleIcon,
  Loading02Icon,
  LockIcon,
  MapsIcon,
  Megaphone01Icon,
  Menu01Icon,
  MessageBlockedIcon,
  MessageQuestionIcon,
  MessageSquareIcon,
  MessageSquarePlusIcon,
  MinimizeIcon,
  MinusIcon,
  MonitorIcon,
  MonitorSmartphoneIcon,
  Moon02Icon,
  MoreHorizontalIcon,
  MusicNote01Icon,
  NetworkIcon,
  Note01Icon,
  PaletteIcon,
  PanelLeftCloseIcon,
  PanelLeftIcon,
  PanelLeftOpenIcon,
  PanelRightIcon,
  PaperclipIcon as PaperclipIconData,
  PauseIcon,
  PenTool01Icon,
  PinIcon,
  Plug01Icon,
  PlusIcon,
  QrCodeIcon,
  Redo02Icon,
  RefreshCcwIcon,
  RefreshCwIcon,
  RegexIcon,
  RepeatIcon,
  ReplaceAllIcon,
  ReplaceIcon,
  Rotate01Icon,
  RotateCcwIcon,
  RulerIcon,
  SaveIcon,
  ScissorsIcon,
  Search01Icon,
  SearchList01Icon,
  Sent02Icon,
  ServerIcon,
  Settings01Icon,
  ShieldAlertIcon,
  ShieldCheckIcon,
  ShuffleIcon,
  SkullIcon,
  SlidersHorizontalIcon,
  SmartPhone01Icon,
  SparklesIcon,
  SquareArrowUpRightIcon,
  SquareTerminalIcon,
  StarIcon,
  SunIcon,
  Tablet01Icon,
  Tag01Icon,
  TriangleAlertIcon,
  TypeIcon,
  UnavailableIcon,
  Undo02Icon,
  UnfoldMoreIcon,
  Unlink01Icon,
  Upload01Icon,
  UserIcon,
  UserPlusIcon,
  UsersIcon,
  Video01Icon,
  WholeWordIcon,
  Wifi01Icon,
  WifiOff01Icon,
  Wrench01Icon,
  XIcon as XIconData,
  ZapIcon,
  ZoomInIcon,
  ZoomOutIcon
} from '@hugeicons/core-free-icons'
import { HugeiconsIcon, type IconSvgElement } from '@hugeicons/react'
import {
  type ForwardRefExoticComponent,
  forwardRef,
  type RefAttributes,
  type SVGProps
} from 'react'

export interface TermulIconProps extends SVGProps<SVGSVGElement> {
  size?: number | string
}

export type TermulIcon = ForwardRefExoticComponent<TermulIconProps & RefAttributes<SVGSVGElement>>

/** Two pane edges and an arrow to each: the page fills the pane. */
const FULL_WIDTH_ICON: IconSvgElement = [
  [
    'path',
    {
      d: 'M3 5V19M21 5V19M7 12H17M9.5 9.5L7 12L9.5 14.5M14.5 9.5L17 12L14.5 14.5',
      stroke: 'currentColor',
      strokeLinecap: 'round',
      strokeLinejoin: 'round',
      strokeWidth: '1.5',
      key: '0'
    }
  ]
]

function hugeIcon(name: string, icon: IconSvgElement): TermulIcon {
  const Icon = forwardRef<SVGSVGElement, TermulIconProps>(function TermulIcon(
    { size = 24, strokeWidth, children: _children, ...props },
    ref
  ) {
    const requestedStrokeWidth = Number(strokeWidth ?? 1.5)
    const safeStrokeWidth = Number.isFinite(requestedStrokeWidth) ? requestedStrokeWidth : 1.5

    return (
      <HugeiconsIcon
        ref={ref}
        icon={icon}
        size={size}
        color="currentColor"
        strokeWidth={safeStrokeWidth}
        aria-hidden={props['aria-label'] ? undefined : true}
        focusable="false"
        data-termul-icon={name}
        {...props}
      />
    )
  })

  Icon.displayName = name
  return Icon
}

// Hugeicons free Stroke Rounded. Call sites keep the existing component names.
export const Search = hugeIcon('Search', Search01Icon)
export const Home = hugeIcon('Home', Home01Icon)
export const Settings = hugeIcon('Settings', Settings01Icon)
export const Download = hugeIcon('Download', Download01Icon)
export const Upload = hugeIcon('Upload', Upload01Icon)
export const User = hugeIcon('User', UserIcon)
export const UserPlus = hugeIcon('UserPlus', UserPlusIcon)
export const Users = hugeIcon('Users', UsersIcon)
export const Sun = hugeIcon('Sun', SunIcon)
export const Moon = hugeIcon('Moon', Moon02Icon)
export const Lightbulb = hugeIcon('Lightbulb', Idea01Icon)
export const X = hugeIcon('X', XIconData)
export const Plus = hugeIcon('Plus', PlusIcon)
export const Minus = hugeIcon('Minus', MinusIcon)
export const Check = hugeIcon('Check', CheckIcon)
export const Eye = hugeIcon('Eye', EyeIcon)
export const Grid3X3 = hugeIcon('Grid3X3', Grid3X3Icon)
export const MessageOff = hugeIcon('MessageOff', MessageBlockedIcon)
export const MessageSquare = hugeIcon('MessageSquare', MessageSquareIcon)
export const Inbox = hugeIcon('Inbox', InboxIcon)
export const Info = hugeIcon('Info', InformationCircleIcon)
export const Sliders = hugeIcon('Sliders', SlidersHorizontalIcon)
export const Bookmark = hugeIcon('Bookmark', Bookmark02Icon)
export const Trash2 = hugeIcon('Trash2', Delete01Icon)
export const Save = hugeIcon('Save', SaveIcon)
export const VideoIcon = hugeIcon('VideoIcon', Video01Icon)
export const FileText = hugeIcon('FileText', FileTextIconData)
export const Globe = hugeIcon('Globe', Globe02Icon)
export const MoreHorizontal = hugeIcon('MoreHorizontal', MoreHorizontalIcon)
export const ZoomIn = hugeIcon('ZoomIn', ZoomInIcon)
export const ZoomOut = hugeIcon('ZoomOut', ZoomOutIcon)
export const Undo2 = hugeIcon('Undo2', Undo02Icon)
export const Redo2 = hugeIcon('Redo2', Redo02Icon)
export const MousePointer2 = hugeIcon('MousePointer2', Cursor01Icon)
export const ArrowLeft = hugeIcon('ArrowLeft', ArrowLeft02Icon)
export const AlertCircle = hugeIcon('AlertCircle', AlertCircleIcon)
export const AlertTriangle = hugeIcon('AlertTriangle', TriangleAlertIcon)
export const AlignLeft = hugeIcon('AlignLeft', AlignLeftIcon)
export const Archive = hugeIcon('Archive', ArchiveIcon)
export const ArchiveRestore = hugeIcon('ArchiveRestore', ArchiveRestoreIcon)
export const ArrowDown = hugeIcon('ArrowDown', ArrowDown02Icon)
export const ArrowDownLeft = hugeIcon('ArrowDownLeft', ArrowDownLeft02Icon)
export const ArrowRight = hugeIcon('ArrowRight', ArrowRight02Icon)
export const ArrowRightLeft = hugeIcon('ArrowRightLeft', ArrowLeftRightIcon)
export const ArrowUp = hugeIcon('ArrowUp', ArrowUp02Icon)
export const ArrowUpCircle = hugeIcon('ArrowUpCircle', CircleArrowUp02Icon)
export const Ban = hugeIcon('Ban', UnavailableIcon)
export const Bell = hugeIcon('Bell', BellIcon)
export const Bot = hugeIcon('Bot', BotIcon)
export const Braces = hugeIcon('Braces', BracesIcon)
export const Brain = hugeIcon('Brain', BrainIcon)
export const Bug = hugeIcon('Bug', Bug01Icon)
export const Calendar = hugeIcon('Calendar', Calendar01Icon)
export const Camera = hugeIcon('Camera', Camera01Icon)
export const Chat = hugeIcon('Chat', Chat01Icon)
export const CaseSensitive = hugeIcon('CaseSensitive', CaseSensitiveIcon)
export const CheckCircle2 = hugeIcon('CheckCircle2', CheckmarkCircle02Icon)
export const ChevronDown = hugeIcon('ChevronDown', ChevronDownIconData)
export const ChevronLeft = hugeIcon('ChevronLeft', ChevronLeftIcon)
export const ChevronRight = hugeIcon('ChevronRight', ChevronRightIcon)
export const ChevronUp = hugeIcon('ChevronUp', ChevronUpIcon)
export const ChevronsDownUp = hugeIcon('ChevronsDownUp', ChevronsDownUpIcon)
export const ChevronsLeft = hugeIcon('ChevronsLeft', ChevronsLeftIcon)
export const ChevronsRight = hugeIcon('ChevronsRight', ChevronsRightIcon)
export const ChevronsUpDown = hugeIcon('ChevronsUpDown', UnfoldMoreIcon)
export const Circle = hugeIcon('Circle', CircleIcon)
export const CircleDot = hugeIcon('CircleDot', CircleDotIcon)
export const Clipboard = hugeIcon('Clipboard', ClipboardIcon)
export const ClipboardPaste = hugeIcon('ClipboardPaste', ClipboardPasteIcon)
export const Clock = hugeIcon('Clock', Clock01Icon)
export const Code2 = hugeIcon('Code2', CodeIcon)
export const Columns2 = hugeIcon('Columns2', Layout2ColumnIcon)
export const Columns3 = hugeIcon('Columns3', Layout3ColumnIcon)
export const Copy = hugeIcon('Copy', CopyIcon)
export const CopyX = hugeIcon('CopyX', CopyXIcon)
export const Cpu = hugeIcon('Cpu', CpuIcon)
export const Dot = hugeIcon('Dot', DotIcon)
export const ExternalLink = hugeIcon('ExternalLink', ExternalLinkIcon)
export const Edit = hugeIcon('Edit', Edit01Icon)
export const EyeOff = hugeIcon('EyeOff', EyeOffIcon)
export const File = hugeIcon('File', File02Icon)
export const FileCode = hugeIcon('FileCode', FileCodeIcon)
export const FullWidth = hugeIcon('FullWidth', FULL_WIDTH_ICON)
export const FileDiff = hugeIcon('FileDiff', FileDiffIcon)
export const FileEdit = hugeIcon('FileEdit', FileEditIcon)
// Agent permission modes (composer mode menu).
export const FolderEdit = hugeIcon('FolderEdit', FolderEditIcon)
export const Hand = hugeIcon('Hand', HandIcon)
export const Maps = hugeIcon('Maps', MapsIcon)
export const MessageQuestion = hugeIcon('MessageQuestion', MessageQuestionIcon)
export const FilePlus = hugeIcon('FilePlus', FilePlusIcon)
export const FileQuestion = hugeIcon('FileQuestion', FileQuestionMarkIcon)
export const Files = hugeIcon('Files', Files01Icon)
export const Folder = hugeIcon('Folder', Folder01Icon)
export const FolderGit2 = hugeIcon('FolderGit2', FolderGit2Icon)
export const FolderInput = hugeIcon('FolderInput', FolderInputIcon)
export const FolderKanban = hugeIcon('FolderKanban', FolderKanbanIcon)
export const FolderOpen = hugeIcon('FolderOpen', FolderOpenIcon)
export const FolderPlus = hugeIcon('FolderPlus', FolderPlusIcon)
export const GitBranch = hugeIcon('GitBranch', GitBranchIcon)
export const GitCommit = hugeIcon('GitCommit', GitCommitHorizontalIcon)
export const GitMerge = hugeIcon('GitMerge', GitMergeIcon)
export const GripVertical = hugeIcon('GripVertical', GripVerticalIcon)
export const Hash = hugeIcon('Hash', HashIcon)
export const HelpCircle = hugeIcon('HelpCircle', HelpCircleIcon)
export const History = hugeIcon('History', HistoryIcon)
export const Hourglass = hugeIcon('Hourglass', HourglassIcon)
export const ImageIcon = hugeIcon('ImageIcon', Image02Icon)
export const KeySquare = hugeIcon('KeySquare', KeySquareIcon)
export const KeyRound = hugeIcon('KeyRound', KeyRoundIcon)
export const Keyboard = hugeIcon('Keyboard', KeyboardIcon)
export const Layers = hugeIcon('Layers', Layers01Icon)
export const Link2 = hugeIcon('Link2', Link01Icon)
export const BlockQuote = hugeIcon('BlockQuote', LeftToRightBlockQuoteIcon)
export const List = hugeIcon('List', ListIcon)
export const ListChecks = hugeIcon('ListChecks', ListChecksIcon)
export const Loader2 = hugeIcon('Loader2', Loading02Icon)
export const LoaderCircle = hugeIcon('LoaderCircle', LoaderCircleIcon)
export const Maximize2 = hugeIcon('Maximize2', ArrowExpandIcon)
export const Minimize2 = hugeIcon('Minimize2', MinimizeIcon)
export const Menu = hugeIcon('Menu', Menu01Icon)
export const MessageSquarePlus = hugeIcon('MessageSquarePlus', MessageSquarePlusIcon)
export const Monitor = hugeIcon('Monitor', MonitorIcon)
export const Music2Icon = hugeIcon('Music2Icon', MusicNote01Icon)
export const Network = hugeIcon('Network', NetworkIcon)
export const Palette = hugeIcon('Palette', PaletteIcon)
export const PanelLeft = hugeIcon('PanelLeft', PanelLeftIcon)
// Named by action: in Hugeicons `PanelLeftOpenIcon` points left (collapse) and
// `PanelLeftCloseIcon` points right (expand), the reverse of their names.
export const PanelLeftCollapse = hugeIcon('PanelLeftCollapse', PanelLeftOpenIcon)
export const PanelLeftExpand = hugeIcon('PanelLeftExpand', PanelLeftCloseIcon)
export const PanelRight = hugeIcon('PanelRight', PanelRightIcon)
export const Paperclip = hugeIcon('Paperclip', PaperclipIconData)
export const PenTool = hugeIcon('PenTool', PenTool01Icon)
export const Pin = hugeIcon('Pin', PinIcon)
/** A box with an arrow out of it: open in a window of its own. */
export const PopOut = hugeIcon('PopOut', SquareArrowUpRightIcon)
export const RefreshCcw = hugeIcon('RefreshCcw', RefreshCcwIcon)
export const RefreshCw = hugeIcon('RefreshCw', RefreshCwIcon)
export const Regex = hugeIcon('Regex', RegexIcon)
export const Repeat = hugeIcon('Repeat', RepeatIcon)
export const Replace = hugeIcon('Replace', ReplaceIcon)
export const ReplaceAll = hugeIcon('ReplaceAll', ReplaceAllIcon)
export const RotateCcw = hugeIcon('RotateCcw', RotateCcwIcon)
export const RotateCw = hugeIcon('RotateCw', Rotate01Icon)
export const Crop = hugeIcon('Crop', CropIcon)
export const Lock = hugeIcon('Lock', LockIcon)
export const Pause = hugeIcon('Pause', PauseIcon)
export const Plug = hugeIcon('Plug', Plug01Icon)
export const Ruler = hugeIcon('Ruler', RulerIcon)
export const Smartphone = hugeIcon('Smartphone', SmartPhone01Icon)
export const Tablet = hugeIcon('Tablet', Tablet01Icon)
export const Scissors = hugeIcon('Scissors', ScissorsIcon)
export const Send = hugeIcon('Send', Sent02Icon)
export const Server = hugeIcon('Server', ServerIcon)
export const ShieldAlert = hugeIcon('ShieldAlert', ShieldAlertIcon)
export const ShieldCheck = hugeIcon('ShieldCheck', ShieldCheckIcon)
export const Star = hugeIcon('Star', StarIcon)
export const Shuffle = hugeIcon('Shuffle', ShuffleIcon)
export const Skull = hugeIcon('Skull', SkullIcon)
export const Sparkles = hugeIcon('Sparkles', SparklesIcon)
export const Terminal = hugeIcon('Terminal', ComputerTerminal01Icon)
export const TerminalSquare = hugeIcon('TerminalSquare', SquareTerminalIcon)
export const Tag = hugeIcon('Tag', Tag01Icon)
export const Type = hugeIcon('Type', TypeIcon)
export const Unlink = hugeIcon('Unlink', Unlink01Icon)
export const WholeWord = hugeIcon('WholeWord', WholeWordIcon)
export const Wifi = hugeIcon('Wifi', Wifi01Icon)
export const WifiOff = hugeIcon('WifiOff', WifiOff01Icon)
export const Wrench = hugeIcon('Wrench', Wrench01Icon)
export const XCircle = hugeIcon('XCircle', CancelCircleIcon)
export const Zap = hugeIcon('Zap', ZapIcon)

// The stop button fills this square, so this glyph stays in the app.
export const Square = forwardRef<SVGSVGElement, TermulIconProps>(function Square(
  { size = 24, strokeWidth, children: _children, ...props },
  ref
) {
  const requestedStrokeWidth = Number(strokeWidth ?? 1.5)
  const safeStrokeWidth = Number.isFinite(requestedStrokeWidth) ? requestedStrokeWidth : 1.5

  return (
    // biome-ignore lint/a11y/noSvgWithoutTitle: aria-hidden is set unless the caller passes aria-label
    <svg
      ref={ref}
      aria-hidden={props['aria-label'] ? undefined : true}
      focusable="false"
      fill="none"
      stroke="currentColor"
      strokeWidth={safeStrokeWidth}
      strokeLinecap="round"
      strokeLinejoin="round"
      viewBox="0 0 24 24"
      width={size}
      height={size}
      data-termul-icon="Square"
      {...props}
    >
      <rect x="4" y="4" width="16" height="16" rx="1" />
    </svg>
  )
})

export const ChevronDownIcon = ChevronDown
export const Clock3 = Clock
export const FilePen = FileEdit
export const FileTextIcon = FileText
export const GitCommitHorizontal = GitCommit
export const GlobeIcon = Globe
export const PaperclipIcon = Paperclip
export const Settings2 = Settings
export const SlidersHorizontal = Sliders
export const XIcon = X

export const CircleCheck = hugeIcon('CircleCheck', CircleCheckIcon)
export const CircleDashed = hugeIcon('CircleDashed', CircleDashedIcon)
export const CircleMinus = hugeIcon('CircleMinus', CircleMinusIcon)
export const Comment = hugeIcon('Comment', Comment01Icon)
export const Github = hugeIcon('Github', Github01Icon)
export const GitPullRequest = hugeIcon('GitPullRequest', GitPullRequestIcon)
export const GitPullRequestClosed = hugeIcon('GitPullRequestClosed', GitPullRequestClosedIcon)
export const GitPullRequestDraft = hugeIcon('GitPullRequestDraft', GitPullRequestDraftIcon)

// V2 glyphs (Paper "Sidebar" and "Tool strip" frames).
export const ChatEdit = hugeIcon('ChatEdit', ChatEdit01Icon)
export const SearchList = hugeIcon('SearchList', SearchList01Icon)
export const Canvas = hugeIcon('Canvas', CanvasIcon)
export const CalendarClock = hugeIcon('CalendarClock', CalendarClockIcon)
export const CalendarX = hugeIcon('CalendarX', CalendarXIcon)
export const Note = hugeIcon('Note', Note01Icon)
// Drawn by the Rune client only: its icon catalog is generated from this module.
export const Remote = hugeIcon('Remote', ComputerPhoneSyncIcon)

// Crew settings glyphs.
export const Banknote = hugeIcon('Banknote', BanknoteIcon)
export const Compass = hugeIcon('Compass', CompassIcon)
export const Megaphone = hugeIcon('Megaphone', Megaphone01Icon)
export const MonitorSmartphone = hugeIcon('MonitorSmartphone', MonitorSmartphoneIcon)
export const AtSign = hugeIcon('AtSign', AtIcon)
export const Folder2 = hugeIcon('Folder2', Folder02Icon)
export const QrCode = hugeIcon('QrCode', QrCodeIcon)
