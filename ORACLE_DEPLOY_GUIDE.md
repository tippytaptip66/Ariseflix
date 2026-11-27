# Deploying AriseFlix on Oracle Cloud "Always Free" (\$0 Forever)

This guide walks you through hosting **AriseFlix** 24/7 for free on an Oracle Cloud Always Free VM using Docker (`docker-compose.yml` + `Dockerfile` + `Caddyfile`).

---

## Step 1: Create an Oracle Cloud Free Account & VM
1. Sign up at [cloud.oracle.com](https://www.oracle.com/cloud/free/) (requires a valid card for verification; stay on **Always Free** shapes and you pay \$0).
2. Go to **Compute → Instances → Create Instance**:
   * **Name:** `ariseflix`
   * **Image:** **Ubuntu 24.04** (or 22.04)
   * **Shape:** Click **Change Shape → Ampere (ARM)** (`VM.Standard.A1.Flex`, e.g. **2 OCPUs, 12 GB RAM** — Always Free includes up to 4 OCPUs / 24 GB RAM!). *If ARM is temporarily out of capacity, use `VM.Standard.E2.1.Micro` (AMD).*
   * **Networking:** Ensure **Assign a public IPv4 address** is checked.
   * **SSH Keys:** Download the generated private key (`ssh-key-*.key`).
3. Click **Create** and copy the instance's **Public IP Address**.

---

## Step 2: Open Ports 80 & 443 in Oracle Cloud Firewall
1. On your instance page, click the **Subnet** link → click the **Default Security List**.
2. Click **Add Ingress Rules** and add two rules:
   * **Source CIDR:** `0.0.0.0/0` | **IP Protocol:** `TCP` | **Destination Port Range:** `80`
   * **Source CIDR:** `0.0.0.0/0` | **IP Protocol:** `TCP` | **Destination Port Range:** `443`

---

## Step 3: SSH Into Your Server & Install Docker
From PowerShell on your Windows PC:
```powershell
ssh -i C:\path\to\ssh-key.key ubuntu@YOUR_ORACLE_PUBLIC_IP
```

Once logged in to Ubuntu, run:
```bash
# Open ports 80 and 443 inside Ubuntu's Oracle iptables rules
sudo iptables -I INPUT 6 -m state --state NEW -p tcp --dport 80 -j ACCEPT
sudo iptables -I INPUT 6 -m state --state NEW -p tcp --dport 443 -j ACCEPT
sudo netfilter-persistent save || true

# Install Docker & Docker Compose plugin
curl -fsSL https://get.docker.com | sudo sh
sudo usermod -aG docker $USER
newgrp docker
```

---

## Step 4: Upload AriseFlix to Your Oracle VM
From a **new PowerShell window on your Windows PC**, copy the project folder (including your already-authenticated `data\telegram.session` and `.env`!):

```powershell
scp -i C:\path\to\ssh-key.key -r `
  C:\Users\admin\.gemini\antigravity\scratch\telegram-movie-streaming `
  ubuntu@YOUR_ORACLE_PUBLIC_IP:~/ariseflix
```

*(Note: Before deploying publicly, change `ADMIN_PASSWORD` and `SESSION_SECRET` in `.env` to strong secrets!)*

---

## Step 5: Launch AriseFlix 24/7
Back in your Ubuntu SSH session:
```bash
cd ~/ariseflix
rm -rf target
docker compose up -d --build
```
*(The first Rust build inside Docker takes ~3–5 minutes; after that it starts automatically on every reboot.)*

Check logs to confirm everything is running:
```bash
docker compose logs -f ariseflix
```

Open your browser to **`http://YOUR_ORACLE_PUBLIC_IP`** (and `/admin` to sync movies)!

---

## Optional: Free Custom Domain + Automatic HTTPS
If you connect a domain (or free subdomain like DuckDNS/Cloudflare) pointing to `YOUR_ORACLE_PUBLIC_IP`, edit `Caddyfile`:
```caddy
your-domain.duckdns.org {
    reverse_proxy ariseflix:3000 {
        flush_interval -1
    }
}
```
Then run `docker compose restart caddy` — Caddy automatically provisions a free Let's Encrypt SSL certificate.
