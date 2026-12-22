#!/bin/bash

# Exit on error
set -e

# Configuration
IMAGE_NAME="expense_settle"
CONTAINER_NAME="expense_settle_app"
PORT=8080
LOCAL_DATA_DIR="$(pwd)/data"
# The path inside the container where the app stores data
CONTAINER_DATA_DIR="/root/.local/share/expense_settle"

echo "--- Starting Deployment ---"

# 1. Ensure local data directory exists
echo "[1/4] Preparing local data directory: $LOCAL_DATA_DIR"
mkdir -p "$LOCAL_DATA_DIR"

# 2. Build the Docker image
echo "[2/4] Building Docker image: $IMAGE_NAME..."
docker build -t "$IMAGE_NAME" .

# 3. Stop and remove any existing container with the same name
echo "[3/4] Cleaning up old containers..."
if [ "$(docker ps -aq -f name=^/${CONTAINER_NAME}$)" ]; then
    echo "Stopping and removing existing container: $CONTAINER_NAME"
    docker stop "$CONTAINER_NAME"
    docker rm "$CONTAINER_NAME"
fi

# 4. Run the new container
echo "[4/4] Starting new container: $CONTAINER_NAME..."
# We use --env-file .env to load all variables from the .env file
docker run -d \
    --name "$CONTAINER_NAME" \
    -p "$PORT:$PORT" \
    -v "$LOCAL_DATA_DIR:$CONTAINER_DATA_DIR" \
    --env-file .env \
    "$IMAGE_NAME"

echo "--- Deployment Successful ---"
echo "Application is running at http://localhost:$PORT"
echo "Data is being persisted in: $LOCAL_DATA_DIR"
