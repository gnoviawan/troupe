/**
 * The Rail's shared layout model (issue #2957): pure functions over the
 * `sidebar/layout` record. The Rune model ports them one to one
 * (`model::sidebar_layout`), pinned by the `sidebar-layout` store vectors.
 */

export {
  matchRailFilter,
  normalizeRailFilter,
  type RailFilterHit,
  type RailFilterProject
} from './filter'
export { applySidebarOp, emptySidebarLayout, inHeldFolder, ownEntry, sortByKey } from './ops'
export { impliedKey, isOrderKey, keyBetween, spreadKeys } from './order-key'
export { isSupportedSidebarLayout, parseSidebarLayout } from './parse'
export {
  arrangementFromGroups,
  chatDropBounds,
  chatMoveBlocks,
  chatSortKey,
  isProjectExpanded,
  layoutSidebarChats,
  layoutSidebarProjects,
  orderedChatIds,
  planChatMove,
  planChatPin,
  planChatPlace,
  projectArrangement,
  pruneSidebarLayout,
  type SidebarChat,
  type SidebarChatLayout,
  type SidebarProjectLayout,
  sameArrangement,
  sidebarLayoutFromProjectPrefs
} from './view'
export {
  compareNames,
  DEFAULT_RAIL_VIEW,
  holdOrder,
  isDefaultRailView,
  matchRailShow,
  type RailChatState,
  type RailView,
  railView,
  type SortableChat,
  type SortableProject,
  sortChatLayout,
  sortProjectIds
} from './view-options'
