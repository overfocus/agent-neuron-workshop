/** What a meal costs, in cents. */
export const total = (items) => items.reduce((sum, item) => sum + item.cents, 0);
