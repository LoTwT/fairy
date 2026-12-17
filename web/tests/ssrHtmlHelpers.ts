export function findStartTags(html: string, tagName?: string): string[] {
  const tagPattern = tagName ? tagName : '[a-zA-Z][\\w:-]*'
  const regex = new RegExp(`<${tagPattern}(?=[\\s/>])(?:"[^"]*"|'[^']*'|[^>"'])*>`, 'gi')
  return html.match(regex) ?? []
}

export function parseStartTagAttributes(startTag: string): Map<string, string | true> {
  const attrs = new Map<string, string | true>()
  const inner = startTag.replace(/^<[a-zA-Z][\w:-]*/, '').replace(/\/?>$/, '')
  const attrRegex = /([a-zA-Z_:][\w:.-]*)(?:\s*=\s*(?:"([^"]*)"|'([^']*)'|([^\s"'=<>`]+)))?/g
  let match: RegExpExecArray | null
  while ((match = attrRegex.exec(inner)) !== null) {
    const name = match[1].toLowerCase()
    const value = match[2] ?? match[3] ?? match[4]
    attrs.set(name, value !== undefined ? value : true)
  }
  return attrs
}

export function findStartTagsByAttr(
  html: string,
  attrName: string,
  attrValue: string,
  tagName?: string,
): string[] {
  const normalizedAttr = attrName.toLowerCase()
  return findStartTags(html, tagName).filter(
    (tag) => parseStartTagAttributes(tag).get(normalizedAttr) === attrValue,
  )
}

export function getStartTagAttr(startTag: string, attrName: string): string | true | undefined {
  return parseStartTagAttributes(startTag).get(attrName.toLowerCase())
}

export function hasStartTagAttr(startTag: string, attrName: string): boolean {
  return parseStartTagAttributes(startTag).has(attrName.toLowerCase())
}

export function getStartTagClassTokens(startTag: string): string[] {
  const classAttr = getStartTagAttr(startTag, 'class')
  if (typeof classAttr !== 'string') return []
  return classAttr
    .trim()
    .split(/\s+/)
    .filter((token) => token.length > 0)
}
