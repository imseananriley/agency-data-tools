#!/bin/bash
# Read secrets from YAML and create .env file
# Usage: ./scripts/setup-env.sh

set -e
umask 077

SECRETS_FILE="secrets/datadynamics.yaml"
ENV_FILE=".env"

if [ ! -f "$SECRETS_FILE" ]; then
    echo "Error: $SECRETS_FILE not found"
    exit 1
fi

# Extract values from YAML using grep/awk (no yaml parser needed for flat format)
CLIENT_ID=$(grep 'Client ID:' "$SECRETS_FILE" | awk '{print $3}')
CLIENT_SECRET=$(grep 'Client Secret:' "$SECRETS_FILE" | awk '{print $3}')

if [ -z "$CLIENT_ID" ] || [ -z "$CLIENT_SECRET" ]; then
    echo "Error: Could not extract credentials from $SECRETS_FILE"
    exit 1
fi

cat > "$ENV_FILE" << EOF
# Fannie Mae Developer Portal credentials
FANNIE_CLIENT_ID=$CLIENT_ID
FANNIE_CLIENT_SECRET=$CLIENT_SECRET

# Optional object-storage credentials. Fill these locally if needed.
R2_ACCOUNT_ID=
R2_ACCESS_KEY_ID=
R2_SECRET_ACCESS_KEY=

# Local application authentication. Generate unique random values.
APP_PASSWORD=
FLIGHT_API_KEY=
EOF

echo "✅ Created $ENV_FILE with Fannie Mae credentials"
echo ""
echo "⚠️  Fill in APP_PASSWORD and FLIGHT_API_KEY before starting the app."
echo "   Add optional object-storage credentials only if ingestion needs them."
