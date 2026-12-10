import type { Channel, Country, Category } from './Channel'
import { availableCountries, availableCategories } from './channelFilters'
import { translateCategory, spanishCountryName } from './translate'

export interface FilterOption {
  value: string
  label: string
}

export function countryOptions(channels: Channel[], countries: Country[]): FilterOption[] {
  const present = new Set(availableCountries(channels))
  const named: { value: string; name: string; flag: string }[] = []
  for (const c of countries) {
    if (!present.has(c.code)) continue
    named.push({ value: c.code, name: spanishCountryName(c.code, c.name), flag: c.flag })
  }
  named.sort((a, b) => a.name.localeCompare(b.name))
  const options: FilterOption[] = []
  for (const c of named) options.push({ value: c.value, label: countryLabel(c.flag, c.name) })
  return options
}

function countryLabel(flag: string, name: string): string {
  if (!flag) return name
  return `${flag} ${name}`
}

export function categoryOptions(channels: Channel[], categories: Category[]): FilterOption[] {
  const present = new Set(availableCategories(channels))
  const options: FilterOption[] = []
  for (const c of categories) {
    if (!present.has(c.id)) continue
    options.push({ value: c.id, label: translateCategory(c.id) })
  }
  return options.sort((a, b) => a.label.localeCompare(b.label))
}
