#!/bin/sh
# Puts Mercury on Fly: asks for a name and a region, makes the disk and the secret key once, and
# starts one copy. Run it again later to deploy new code.
set -eu
cd "$(dirname "$0")/.."
command -v fly >/dev/null || { echo "Install the fly program first and sign in with: fly auth login"; exit 1; }
printf 'Name of your app (its address becomes https://NAME.fly.dev): '
read -r app
printf 'Region [yyz, Toronto]: '
read -r region
region=${region:-yyz}
fly status --app "$app" >/dev/null 2>&1 || fly apps create "$app"
# When one of these lists cannot be read, the script ends here: what is there must not be made again.
volumes=$(fly volumes list --app "$app")
secrets=$(fly secrets list --app "$app")
case $volumes in
  *mercury_data*) ;;
  *) fly volumes create mercury_data --app "$app" --region "$region" --size 10 --yes ;;
esac
case $secrets in
  *MERCURY_SECRET_KEY*) ;;
  *)
    key=$(openssl rand -hex 32)
    # Handed over on standard input, so that it appears in no list of running programs.
    printf 'MERCURY_SECRET_KEY=%s\n' "$key" | fly secrets import --app "$app" --stage
    echo "The secret key of this server. Keep it in your password manager, Fly never shows it again:"
    echo "$key" ;;
esac
fly deploy . --config deploy/fly.toml --dockerfile deploy/Dockerfile --app "$app" --primary-region "$region" --ha=false
echo "The link that makes you the owner is in the log: fly logs --app $app"
