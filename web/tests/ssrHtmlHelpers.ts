const COMMENT_OR_START_TAG_REGEX =
  /<!--[\s\S]*?(?:-->|$)|(<([a-zA-Z][\w:-]*)(?=[\s/>])(?:"[^"]*"|'[^']*'|[^>"'])*>)/g

function isWhitespace(ch: string): boolean {
  return ch === ' ' || ch === '\t' || ch === '\n' || ch === '\r' || ch === '\f'
}

function isAttrNameTerminator(ch: string): boolean {
  return (
    isWhitespace(ch) ||
    ch === '=' ||
    ch === '/' ||
    ch === '>' ||
    ch === '"' ||
    ch === "'" ||
    ch === '<'
  )
}

export function findStartTags(html: string, tagName?: string): string[] {
  const expectedTag = tagName?.toLowerCase()
  const tags: string[] = []
  COMMENT_OR_START_TAG_REGEX.lastIndex = 0
  let match: RegExpExecArray | null
  while ((match = COMMENT_OR_START_TAG_REGEX.exec(html)) !== null) {
    const startTag = match[1]
    const matchedName = match[2]
    if (!startTag || !matchedName) {
      continue
    }
    if (!expectedTag || matchedName.toLowerCase() === expectedTag) {
      tags.push(startTag)
    }
  }
  return tags
}

export function parseStartTagAttributes(startTag: string): Map<string, string | true> {
  const attrs = new Map<string, string | true>()
  const tagHeaderMatch = /^<[a-zA-Z][\w:-]*/.exec(startTag)
  if (!tagHeaderMatch) {
    return attrs
  }

  let cursor = tagHeaderMatch[0].length
  let end = startTag.length
  if (end > cursor && startTag[end - 1] === '>') {
    end -= 1
    if (end > cursor && startTag[end - 1] === '/') {
      end -= 1
    }
  }

  while (cursor < end) {
    while (cursor < end && (isWhitespace(startTag[cursor]) || startTag[cursor] === '/')) {
      cursor += 1
    }
    if (cursor >= end) break

    const nameStart = cursor
    while (cursor < end && !isAttrNameTerminator(startTag[cursor])) {
      cursor += 1
    }
    if (cursor === nameStart) {
      cursor += 1
      continue
    }

    const name = startTag.slice(nameStart, cursor).toLowerCase()
    while (cursor < end && isWhitespace(startTag[cursor])) {
      cursor += 1
    }

    let value: string | true = true
    if (cursor < end && startTag[cursor] === '=') {
      cursor += 1
      while (cursor < end && isWhitespace(startTag[cursor])) {
        cursor += 1
      }
      if (cursor < end && (startTag[cursor] === '"' || startTag[cursor] === "'")) {
        const quote = startTag[cursor]
        cursor += 1
        const valueStart = cursor
        while (cursor < end && startTag[cursor] !== quote) {
          cursor += 1
        }
        value = startTag.slice(valueStart, cursor)
        if (cursor < end && startTag[cursor] === quote) {
          cursor += 1
        }
      } else {
        const valueStart = cursor
        while (cursor < end && !isWhitespace(startTag[cursor]) && startTag[cursor] !== '>') {
          cursor += 1
        }
        value = startTag.slice(valueStart, cursor)
      }
    }

    if (!attrs.has(name)) {
      attrs.set(name, value)
    }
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
