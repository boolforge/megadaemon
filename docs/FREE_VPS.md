# The free VPS of MegaDaemon (Oracle Cloud Always Free / AWS Free Tier)

**What this is**: the module `rust-core/src/vps_provision.rs` creates a free
cloud instance, opens the ports that MegaDaemon needs, installs the daemon
on it, runs the bank of tests and publishes the measured report.  Nothing
touches the disk of the tree and **no credential ever leaves the
environment**: the private key of OCI, the secret of AWS and the key of Drive
are read from the environment, used in memory and forgotten.

**MEASURED (2026-12-17)**: every request of both providers is proven
offline against a local server of the loopback (the exact URL, the method,
the headers with their signature, the body and the parsing of the answers):
`rust-core/tests/vps_provision.rs`, 14 tests, all green.

---

## 1. The two free targets

### Oracle Cloud Always Free (the native shape `VM.Standard.A1.Flex`, Arm)

The quota of the free tier, quoted from
<https://docs.oracle.com/en-us/iaas/Content/FreeTier/freetier.htm>:

> **Ampere A1 Compute:** 2 OCPUs and 12 GB of RAM total across all Ampere A1
> instances in the tenancy. If exceeded, existing instances are disabled and
> deleted after 30 days unless the account is upgraded.

> **Regions:** Always Free compute instances and Autonomous AI Databases can
> be provisioned only in the account's home region.

The endpoint of the API of Core Services, from
<https://docs.oracle.com/en-us/iaas/api/>:

> - https://iaas.us-phoenix-1.oraclecloud.com
> - https://iaas.us-ashburn-1.oraclecloud.com
> [...]

(the IPv4-only endpoints are the default of the SDKs and of the CLI; the
dual-stack ones use `https://{service}.{region}.ds.oci.oraclecloud.com`).

The signing of the requests, quoted from
<https://docs.public.content.oci.oraclecloud.com/en-us/iaas/Content/API/Concepts/signingrequests.htm>:

> For GET and DELETE requests (when there's no content in the request body),
> the signing string must include at least these headers: `(request-target)`,
> `host`, `date` or `x-date`.
>
> For PUT and POST requests (when there's content in the request body), the
> signing string must include at least these headers: `(request-target)`,
> `host`, `date` or `x-date`, `x-content-sha256`, `content-type`,
> `content-length`.

> Use the private key with the **RSA-SHA256** algorithm.  Set
> `algorithm="rsa-sha256"` in the `Authorization` header.  The resulting
> signature is Base64-encoded.

> `(request-target): get /20160918/instances?availabilityDomain=Pjwf%3A%20PHX-AD-1`
> - The method is lowercase.

The module signs EXACTLY that: the tests rebuild the canonical string from
what the server received and verify the RSA signature with the public key of
the key of the test (`el_lanzamiento_de_oci_tiene_la_forma_exacta`).

### AWS Free Tier (EC2)

From <https://aws.amazon.com/free/>:

> **Eligible EC2 instance types:** `t2.micro` and `t3.micro` for
> Linux/Unix.
>
> **Free usage:** Up to **750 hours per month** for the first **12 months**.

> **Credit card:** A valid credit card is required to create and verify the
> AWS account. You are not charged unless you upgrade to a Paid plan or
> activate paid-only services.

And from <https://docs.aws.amazon.com/awsaccountbilling/latest/aboutv2/free-tier.html>
(the plan that the accounts of today get):

> **Credits:** USD **$100** after creating an AWS account, regardless of plan,
> plus up to another **$100** by completing activities.
>
> **Free plan:** The **Free account plan** lasts up to **six months**, or
> until the credits are fully used - whichever comes first.

The API of EC2 answers in XML (the query protocol) and it is signed with
SigV4.  The parameters, quoted from
<https://docs.aws.amazon.com/AWSEC2/latest/APIReference/API_RunInstances.html>:

> | Parameter | Query API spelling |
> |---|---|
> | `ImageId` | `ImageId` |
> | `InstanceType` | `InstanceType` |
> | `MinCount` | `MinCount` |
> | `MaxCount` | `MaxCount` |
> | `KeyName` | `KeyName` |
> | `SecurityGroupIds` | `SecurityGroupId.N` |
> | `TagSpecifications` | `TagSpecification.N` |
>
> For example, `TagSpecification` is encoded as:
>
> ```text
> TagSpecification.1.ResourceType=instance
> TagSpecification.1.Tag.1.Key=webserver
> TagSpecification.1.Tag.1.Value=production
> ```

The signature, quoted from
<https://docs.aws.amazon.com/IAM/latest/UserGuide/reference_sigv.html>:

> 1. **String to sign** - depends on the request type.
> 2. **Signing key** - a series of calculations, with the result of each step
>    fed into the next.
> 3. **Verification** - when an AWS service receives an authenticated request,
>    it recreates the signature using the authentication information in the
>    request.

The module implements SigV4 with the chain of HMAC-SHA256 and the test
recomputes the signature byte by byte
(`el_run_instances_de_aws_tiene_la_forma_exacta`).

---

## 2. What the boss must supply (the exact list)

The credentials come from the ENVIRONMENT ONLY.  They never enter the tree
(the gate `md-gates secretos` rejects any credential-shaped literal in the
versioned files) and never reach a log, an artifact or the state file (the
test `la_credencial_no_llega_al_log_ni_al_estado` proves it).

### Oracle Cloud

| Variable | What it is | Where it comes from |
|---|---|---|
| `OCI_TENANCY_OCID` | the OCID of the tenancy | console > Identity & Security > Domains |
| `OCI_USER_OCID` | the OCID of the user | console > Identity & Security > Users |
| `OCI_API_KEY_FINGERPRINT` | the fingerprint of the API key | the dialog that creates the key |
| `OCI_PRIVATE_KEY_FILE` | the path of the PEM of the private key | the file that the same dialog downloads |
| `OCI_COMPARTMENT_OCID` | the OCID of the compartment | console > Identity & Security > Compartments |
| `OCI_REGION` (optional) | the region of the tenancy | the default is `us-phoenix-1` |
| `OCI_IMAGE_OCID` (optional) | the image of Ubuntu | the module discovers it when it is missing |
| `OCI_SUBNET_OCID` (optional) | the public subnet | the module discovers it when it is missing |
| `OCI_AVAILABILITY_DOMAIN` (optional) | the availability domain | the API picks one when it is missing |

### AWS

| Variable | What it is | Where it comes from |
|---|---|---|
| `AWS_ACCESS_KEY_ID` | the access key id | console > IAM > Security credentials |
| `AWS_SECRET_ACCESS_KEY` | the secret access key | the same dialog (it is shown ONCE) |
| `AWS_DEFAULT_REGION` | the region | the default of the module is `us-east-1` |
| `AWS_AMI_ID` (optional) | the AMI of Ubuntu 22.04 | the module discovers it when it is missing |
| `AWS_INSTANCE_TYPE` (optional) | the type of the instance | the default is `t3.micro` |

### Drive (only for the report)

| Variable | What it is |
|---|---|
| `MEGADAEMON_GDRIVE_CREDENTIAL` | the credential of Drive (base64 of the JSON) |

Without it the run works and the report stays in the state directory; only
the publication to Drive is skipped.

---

## 3. The automated path (the commands)

```sh
# 0) Which credentials are there (the values are NEVER printed).
megadaemon-core vps doctor

# 1) The exact requests of the run, WITHOUT sending them.
megadaemon-core vps plan --provider oracle
megadaemon-core vps plan --provider aws

# 2) The instance, the ports, the install, the health check and the tests.
megadaemon-core vps provision --provider oracle
megadaemon-core vps provision --provider aws --dry-run

# 3) The teardown: it destroys ONLY the instance that carries the tag
#    megadaemon=vps-sandbox AND the id that is given.
megadaemon-core vps teardown --provider oracle --instance-id ocid1.instance.oc1..XXXX
megadaemon-core vps teardown --provider aws --instance-id i-0123456789abcdef0
```

The report of the run lands in the state directory
(`$MEGADAEMON_STATE_DIR/vps/<provider>.json` and
`.../<provider>-report.md`) and, when the credential of Drive is there, it is
published to Drive.

---

## 4. The manual path (BY HAND)

### 4.1 The console of Oracle (the fastest route)

1. <https://www.oracle.com/cloud/free/> -> **Start for free** -> an account
   with a card (the card is NOT charged while the account stays in the free
   tier, but Oracle asks for it).
2. **Create an API key**: console > **Identity & Security** > **Users** >
   the user > **API Keys** > **Add API Key**.  Oracle generates the private
   key (`the PEM of PKCS#1`) and shows the fingerprint
   (`00:11:22:...:ff`, 16 bytes in hexadecimal, with colons).  **The
   private key is shown ONCE**: save it in a file with mode 0600.
3. **Copy the OCIDs**: the tenancy OCID and the user OCID are in the page of
   the user; the compartment OCID is in **Identity & Security** >
   **Compartments** (the root compartment of the tenancy).
4. **Create the instance**: console > **Compute** > **Instances** >
   **Create instance**:
   - **Placement**: the **home region** of the tenancy (the free tier only
     exists there).
   - **Image**: *Canonical Ubuntu 22.04* (or 24.04) for aarch64.
   - **Shape**: **VM.Standard.A1.Flex** with **2 OCPUs** and **12 GB** (the
     whole allowance of the tenancy: do not go over it).
   - **Networking**: a **VCN** with a **public subnet** (if the tenancy has
     none, the console offers to create one with a public IP).
   - **SSH keys**: add the **public** key.  Oracle does NOT generate the
     pair: the private key stays on the machine of the boss.
5. **Open the ports**: console > **Networking** > **Virtual Cloud Networks**
   > the VCN > **Security Lists** > the default list > **Add Ingress Rules**:

   | Source CIDR | Protocol | Source Port | Destination Port | Description |
   |---|---|---|---|---|
   | 0.0.0.0/0 | TCP | 22 | 22 | megadaemon (ssh) |
   | 0.0.0.0/0 | TCP | 9090 | 9090 | megadaemon (cockpit) |

6. **Connect and install**:

   ```sh
   ssh -i ~/.ssh/oci_vps ubuntu@<public-ip>
   # on the instance
   curl -fsSL -o megadaemon.bin \
     https://github.com/boolforge/megadaemon/releases/latest/download/megadaemon-core-linux-arm64
   curl -fsSL -o megadaemon.bin.sha256 \
     https://github.com/boolforge/megadaemon/releases/latest/download/megadaemon-core-linux-arm64.sha256
   sha256sum -c megadaemon.bin.sha256
   ```

   The script of the module does exactly this and it also starts the
   supervisor and the optional tunnel of cloudflared.

### 4.2 The API of Oracle (the same thing, with curl)

```sh
# The key of the API
export OCI_TENANCY_OCID=ocid1.tenancy.oc1..XXXX
export OCI_USER_OCID=ocid1.user.oc1..XXXX
export OCI_FINGERPRINT=00:11:22:33:44:55:66:77:88:99:aa:bb:cc:dd:ee:ff
export OCI_KEY_FILE=~/.oci/oci_api_key.pem
export OCI_REGION=us-phoenix-1
export OCI_COMPARTMENT_OCID=ocid1.compartment.oc1..XXXX
export HOST=iaas.$OCI_REGION.oraclecloud.com

# The date (the header date of the signature)
DATE=$(date -u "+%Y-%m-%dT%H:%M:%SZ")

# The canonical string (the order of the headers does NOT matter in the
# string, but the headers= parameter of the Authorization must be the SAME
# order) and the signature with the private key.
SIGNED_HEADERS="(request-target) host date x-content-sha256 content-type content-length"
BODY='{"compartmentId":"'"$OCI_COMPARTMENT_OCID"'","displayName":"megadaemon-vps-sandbox","shape":"VM.Standard.A1.Flex","shapeConfig":{"ocpus":2,"memoryInGBs":12},"sourceDetails":{"sourceType":"IMAGE","imageId":"ocid1.image.oc1..XXXX"},"createVnicDetails":{"assignPublicIp":true},"metadata":{"ssh_authorized_keys":"ssh-rsa AAAA..."},"freeformTags":{"megadaemon":"vps-sandbox"}}'
SHA=$(printf '%s' "$BODY" | openssl dgst -sha256 -binary | openssl base64 -A)
TARGET="post /20160918/instances"
SIGNING_STRING="date: $DATE
(request-target): $TARGET
host: $HOST
x-content-sha256: $SHA
content-type: application/json
content-length: $LEN"
SIGNATURE=$(printf '%s' "$SIGNING_STRING" | openssl dgst -sha256 -sign "$OCI_KEY_FILE" | openssl base64 -A)

curl -sS -X POST "https://$HOST/20160918/instances" \
  -H "date: $DATE" \
  -H "x-content-sha256: $SHA" \
  -H "content-type: application/json" \
  -H "Authorization: Signature version=\"1\",headers=\"$SIGNED_HEADERS\",keyId=\"$OCI_TENANCY_OCID/$OCI_USER_OCID/$OCI_FINGERPRINT\",algorithm=\"rsa-sha256\",signature=\"$SIGNATURE\"" \
  -d "$BODY"
```

The rule of the firewall is the same call with `POST
/20160918/securityListRules` and the body `{"securityListId": "...",
"direction": "INGRESS", "protocol": "6", "source": "0.0.0.0/0",
"sourceType": "CIDR_BLOCK", "tcpOptions": {"destinationPortRange": {"min": 22,
"max": 22}}}`.

### 4.3 The console of AWS

1. <https://aws.amazon.com/free/> -> **Create a free account**.  **A credit
   card is required** (quoted above) and the card is only billed if the
   account goes past the free tier.
2. **Create the access key**: console > **IAM** > **Security credentials** >
   **Create access key** > **Command line access**.  **The secret is shown
   ONCE**: save it.
3. **The instance**: console > **EC2** > **Instances** > **Launch instance**:
   - **Application and OS**: Ubuntu 22.04 or 24.04, 64-bit (x86_64).
   - **Instance type**: **t3.micro** (the free one).
   - **Key pair**: **Create new key pair** (the download is the PRIVATE key
     of the instance: it is shown once and AWS never keeps it).
   - **Network**: the **default VPC** of the region and the **default
     security group**.
4. **Open the ports**: **Security groups** > the default group > **Edit
   inbound rules** > **Add rule**: TCP, source `0.0.0.0/0`, destination
   `22` (ssh) and `9090` (cockpit).
5. **Connect and install**:

   ```sh
   ssh -i ~/Downloads/<the-key-pair>.pem ubuntu@<public-ip>
   # on the instance
   curl -fsSL -o megadaemon.bin \
     https://github.com/boolforge/megadaemon/releases/latest/download/megadaemon-core-linux-x86_64
   ```

### 4.4 The API of AWS (with the CLI, the fastest way)

```sh
aws configure                 # the key id and the secret: they stay in ~/.aws
aws ec2 run-instances \
  --image-id resolve:ssm:/aws/service/canonical/ubuntu/server/22.04/stable/current/amd64/hvm/ebs-gp2/ami-id \
  --instance-type t3.micro \
  --key-name megadaemon-vps \
  --security-group-ids sg-XXXXXXXX \
  --count 1 \
  --tag-specifications 'ResourceType=instance,Tags=[{Key=megadaemon,Value=vps-sandbox}]'

aws ec2 authorize-security-group-ingress --group-id sg-XXXXXXXX \
  --ip-permissions 'IpProtocol=tcp,FromPort=22,ToPort=22,IpRanges=[{CidrIp=0.0.0.0/0}]'
```

---

## 5. The traps (the ones that cost the most time)

1. **OCI runs out of capacity.**  The A1 shape is the one that everybody
   wants and the answer of the API is `InternalError` with the message
   **"Out of host capacity."**  It is NOT a quota problem and NOT a
   configuration problem: the tenancy is fine, there is simply no host.  The
   answer is to **retry later** (the capacity appears and disappears during
   the day) and to **rotate the availability domain** (`PHX-AD-1`,
   `PHX-AD-2`, ...).  The module reports the refusal with its code and its
   message; it does not pretend that a retry would be fast.
2. **The region of the free tier is the HOME region of the tenancy.**  The
   free A1 instances cannot be created in another region (quoted above), and
   the capacity of the home region is the one that matters.
3. **The quota is per tenancy, not per instance**: 2 OCPUs and 12 GB in
   TOTAL.  An instance of 1 OCPU and 6 GB plus another of 1 OCPU and 6 GB
   fits; an instance of 4 OCPUs does NOT fit (and the existing ones are
   disabled and deleted after 30 days).
4. **AWS asks for a card.**  The card is not charged inside the free tier,
   but the account cannot be created without it, and the new free plan
   ($100 for 6 months) is a CREDIT, not the old "12 months of t2.micro".
5. **The region of AWS has to have capacity.**  `us-east-1` is the default
   of the module but the free tier of EC2 is available in every commercial
   region: when `RunInstances` answers `InsufficientInstanceCapacity`,
   the region is full (not the quota): change `AWS_DEFAULT_REGION`.
6. **The key of SSH is a PAIR and the private key is shown ONCE.**
   - OCI: the console generates the pair and gives the private key ONCE
     (`the PEM of PKCS#1`, PKCS#1, mode 0600).
   - AWS: `CreateKeyPair` answers the private key ONCE (base64 of a PEM).
     The module writes it with mode 0600 and NEVER prints it.
   - The public key that goes to the instance is the line
     `ssh-rsa AAAAB3NzaC1yc2E... <user>@<host>`.  The module builds it
     from the DER of PKCS#1 and the test compares it with the output of
     `ssh-keygen -y` (`la_clave_publica_de_ssh_es_la_de_ssh_keygen`).
7. **The ports that MegaDaemon needs**: **22** (SSH: the install) and
   **9090** (the cockpit: `/health` answers `{"ok":true,...}`).  The
   bridge of 8787 does NOT exist in this tree (there is no listener on it):
   the rule of it was removed instead of opening a port where nothing
   answers.  The cockpit is bound to `127.0.0.1:9090` by the installer and
   the tunnel of cloudflared reaches it from the inside: the rule of 9090 is
   a convenience, not a requirement.
8. **The firewall of OCI is the security list of the VCN** (and the network
   security group of the VCN, which is empty by default); the firewall of
   AWS is the security group of the instance.  A rule that already exists is
   NOT an error (the run is idempotent): the module treats
   `SecurityListRuleAlreadyExists` and `InvalidPermission.Duplicate` as
   "already open".

---

## 6. The safety of the provisioner

* **It never destroys an instance that it did not create.**  The teardown
  needs the id AND the tag `megadaemon=vps-sandbox`; an instance without
  the tag is refused with a clear error
  (`el_teardown_no_destruye_una_instancia_sin_la_etiqueta`).
* **It is idempotent.**  A second run finds the instance that carries the
  tag and REUSES it: it does not launch a second one
  (`el_flujo_de_oci_es_idempotente`).
* **`--dry-run` sends NOTHING.**  It prints the exact requests (the method,
  the URL, the headers and the body) and the ids that need a discovery are
  marked with `<the id that the API answers>`.
* **Everything it creates is tagged**: the freeform tag `megadaemon=vps-sandbox`
  in OCI and the tag specification of the instance in AWS.
* **The credentials never travel.**  The `Authorization` of the dry run is
  redacted (`signature=<redacted>`, `Credential=<redacted>`) and the
  access key id of AWS travels in the report as its fingerprint
  (`sha16`), never as its value.

---

## 7. What is NOT measured (and the exact command to measure it)

**NOT MEASURED (2026-12-17)**: nothing of the real provisioning was measured,
because no credential exists on this machine: **the sandbox has no card, no
tenancy of OCI and no account of AWS**.  What IS measured offline is the
shape of every request (the URL, the method, the headers with their real
signature, the body, the parsing of the answers), the idempotency, the
teardown, the dry run and the absence of credentials in the outputs.

The first thing to measure, when the boss supplies the credentials:

```sh
# 1) The credentials are there (the values are NEVER printed).
megadaemon-core vps doctor

# 2) The exact requests, WITHOUT sending them.
megadaemon-core vps plan --provider oracle
megadaemon-core vps plan --provider aws

# 3) The instance (this is the first call that touches the network).
megadaemon-core vps provision --provider oracle
megadaemon-core vps provision --provider aws

# 4) The report of the run.
cat "$MEGADAEMON_STATE_DIR/vps/oci.json"
cat "$MEGADAEMON_STATE_DIR/vps/oci-report.md"

# 5) The teardown (ONLY the instance that the module created).
megadaemon-core vps teardown --provider oracle --instance-id <the id of the report>
```

The state file carries the id of the instance, the public IP, the time of
every step, the answer of the health check and the result of the bank of
tests: it is the measured report of the run.

---

## 8. The tests (the offline proof)

```sh
cd rust-core && cargo test --test vps_provision -- --nocapture
```

| Test | What it proves |
|---|---|
| `el_lanzamiento_de_oci_tiene_la_forma_exacta` | the URL, the method, the date, the content type, the hash of the body, the body itself and the RSA signature (verified with the public key) |
| `la_lectura_de_oci_no_firma_el_cuerpo` | a GET has no body and signs only the three generic headers |
| `la_regla_del_firewall_de_oci_es_un_ingress_de_tcp` | the rule of the port (INGRESS, TCP 6, 0.0.0.0/0) |
| `el_teardown_de_oci_es_un_delete_con_el_id` | the destroy is a DELETE with the id |
| `el_run_instances_de_aws_tiene_la_forma_exacta` | the query protocol, the sorted query string, the tags and the signature of SigV4 (recomputed) |
| `el_xml_de_aws_se_interpreta` | the XML of EC2 becomes the state and the public IP |
| `el_teardown_de_aws_es_terminate_instances` | the action of the destroy |
| `el_secreto_no_se_muestra_nunca` | the type of the secret prints its length, never its value |
| `la_autorizacion_del_dry_run_esta_oculta` | the signature and the credential are redacted |
| `el_flujo_de_oci_es_idempotente` | the dry run sends nothing, the first run launches and the second REUSES |
| `el_teardown_no_destruye_una_instancia_sin_la_etiqueta` | an instance without the tag is NEVER destroyed |
| `la_credencial_no_llega_al_log_ni_al_estado` | the secret and the access key are not in the state file nor in the report |
| `el_instalador_verifica_el_hash_y_el_arquitectura` | the installer verifies the SHA-256 and picks the asset of the architecture |
| `la_clave_publica_de_ssh_es_la_de_ssh_keygen` | the public key is the one that OpenSSH reads |

The bank runs against a `TcpListener` of the loopback (the same pattern as
`rust-core/tests/llm_proveedores_free.rs`): **no request of the test
touches the network**.
