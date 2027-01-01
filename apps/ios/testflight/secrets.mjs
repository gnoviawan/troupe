// Finds out which of the three App Store Connect secrets is wrong. The log is public, so nothing
// here returns a value or a part of one.

const KEY_ID = /^[A-Z0-9]{10}$/i
const ISSUER_ID = /^[0-9A-F]{8}(-[0-9A-F]{4}){3}-[0-9A-F]{12}$/i
const QUOTES_AND_SPACES = /["'`“”‘’\s]/g

/** Says what is wrong with the values themselves. A name without an entry looks right. */
export function wrongShapes({ keyId, issuerId, teamId }) {
  const key = keyId.replace(QUOTES_AND_SPACES, '')
  const issuer = issuerId.replace(QUOTES_AND_SPACES, '')
  if (ISSUER_ID.test(key) && KEY_ID.test(issuer) && issuer !== teamId) {
    return {
      ASC_KEY_ID:
        'it holds a UUID, which is what an Issuer ID looks like. It looks swapped with ASC_ISSUER_ID',
      ASC_ISSUER_ID:
        'it holds 10 letters or digits, which is what a Key ID looks like. It looks swapped with ASC_KEY_ID'
    }
  }
  const wrong = {}
  if (key === teamId) {
    wrong.ASC_KEY_ID = 'it holds the same value as APPLE_TEAM_ID. The Key ID is another one'
  } else if (!KEY_ID.test(keyId)) {
    wrong.ASC_KEY_ID = `it must be 10 letters or digits, but ${looksLike(key, KEY_ID, 10)}`
  }
  if (issuer === teamId) {
    wrong.ASC_ISSUER_ID =
      'it holds the same value as APPLE_TEAM_ID. The Issuer ID is a UUID, 36 characters with dashes'
  } else if (!ISSUER_ID.test(issuerId)) {
    wrong.ASC_ISSUER_ID = `it must be a UUID, 36 characters with dashes, but ${looksLike(issuer, ISSUER_ID, 36)}`
  }
  return wrong
}

function looksLike(bare, shape, length) {
  if (shape.test(bare)) return 'it has quotes, spaces or line breaks in it. The rest looks right'
  if (bare.includes('-----BEGIN')) return 'it holds the text of a .p8 file'
  if (/AuthKey_|\.p8$/i.test(bare)) {
    return 'it holds a file name. The Key ID is only the part between AuthKey_ and .p8'
  }
  if (ISSUER_ID.test(bare)) return 'it holds a UUID, which is what an Issuer ID looks like'
  if (KEY_ID.test(bare)) {
    return 'it holds 10 letters or digits, which is what a Key ID or a Team ID looks like'
  }
  if (bare.length === length) return 'it holds something else'
  return `it is too ${bare.length < length ? 'short' : 'long'}`
}

const TEAM_KEYS =
  'App Store Connect, Users and Access, Integrations, App Store Connect API, Team Keys'

/**
 * What to do after Apple refused the team token with a 401. `asIndividual` is Apple's answer to
 * the same key with the token of an individual key: 'accepted', 'refused' or 'unclear'.
 */
export function refusedKey(asIndividual) {
  switch (asIndividual) {
    case 'accepted':
      return `a Team Key. ASC_KEY_ID and ASC_KEY_P8 belong together, but Apple takes them only as an individual key, and such a key cannot sign the app. Make a key with the role Admin in ${TEAM_KEYS}, and replace ASC_KEY_ID, ASC_ISSUER_ID and ASC_KEY_P8.`
    case 'refused':
      return [
        'a key that Apple accepts. Apple refuses this one as a team key and as an individual key, and does not say why. Most likely one of these is true:',
        '  - ASC_KEY_P8 is the file of another key than ASC_KEY_ID. Apple names the file AuthKey_<Key ID>.p8.',
        `  - The key was revoked. Then it is not under Active in ${TEAM_KEYS}.`,
        '  - ASC_ISSUER_ID is from another account. It stands above that same list.',
        '  - The key was made for something else, such as push notifications or in-app purchases. Then it is not in that list either.',
        '  If none of them fits, make a new key with the role Admin there and replace all three secrets.'
      ].join('\n')
    default:
      return 'a key that Apple accepts. Apple refuses this one as a team key, and gave no clear answer to whether it is an individual key. Run the check again.'
  }
}
