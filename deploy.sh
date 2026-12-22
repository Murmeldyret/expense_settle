#!/bin/bash

# Exit on error
set -e

echo "--- Starting Deployment ---"

# 1. Build and start the services using docker compose
echo "[1/2] Building and starting services with docker compose..."
sudo docker compose up -d --build

# 2. Wait a moment for services to initialize
echo "[2/2] Waiting for services to initialize..."
sleep 2

echo "--- Deployment Successful ---"
echo "Application is running at http://localhost"
echo "(Access via Caddy proxy on port 80/443)"
