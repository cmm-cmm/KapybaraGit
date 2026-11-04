export const searchText = (value: string): string => value.toLocaleLowerCase().normalize('NFD').replace(/\p{M}/gu, '').replaceAll('đ', 'd');
export function matchesQuery(value: string, query: string): boolean {
  const normalized = searchText(value);
  return searchText(query).split(/\s+/).filter(Boolean).every(word => normalized.includes(word));
}
