# What a meal costs, in cents: total <cents>...
total() {
  sum=0
  for cents in "$@"; do sum=$((sum + cents)); done
  echo "$sum"
}
