export interface BuiltInList {
  name: string
  detail: string
}

const EXTRA: BuiltInList = {
  name: 'HaGeZi Light',
  detail: 'The extra protection setting’s broader list of ad and tracking hosts',
}

/** The lists Wis subscribes to itself, in the order the engine reads them. */
export function builtInLists(extraProtection: boolean): BuiltInList[] {
  return [
    { name: 'EasyPrivacy', detail: 'Tracker rules (also compiled for WebKit blocking)' },
    { name: 'EasyList', detail: 'Ad + element-hiding rules (also compiled for WebKit blocking)' },
    { name: 'Peter Lowe’s list', detail: 'Ad and tracking servers' },
    ...(extraProtection ? [EXTRA] : []),
    { name: 'uBO scriptlets', detail: 'uBlock Origin’s library for +js(...) rules, from Ghostery’s copy' },
  ]
}
