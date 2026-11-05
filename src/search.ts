export const searchText = (value: string): string => value.toLocaleLowerCase().normalize('NFD').replace(/\p{M}/gu, '').replaceAll('đ', 'd');
export function queryMatcher(query: string): (value: string) => boolean {
  const words = searchText(query).split(/\s+/).filter(Boolean);
  if (!words.length) return () => true;
  return value => { const normalized = searchText(value); return words.every(word => normalized.includes(word)); };
}
export function matchesQuery(value: string, query: string): boolean { return queryMatcher(query)(value); }
