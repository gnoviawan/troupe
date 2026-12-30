/**
 * Settings > Troupe Connect became Settings > Remote access (#2840). The old
 * names stay as aliases so existing imports keep working; the page id
 * `troupe-connect` resolves through `APP_PAGE_ALIASES`.
 */
export {
  RemoteAccessSection as TroupeConnectSection,
  RemoteAccessSettings as TroupeConnectSettings
} from '../remote-access/RemoteAccessSettings'
