# What Freefall needs, on top of tools/exam/Dockerfile. docker build -t joki-race -f tools/race/Dockerfile <freefall checkout>
FROM joki-exam
RUN apt-get update && apt-get install -y --no-install-recommends python3-pip python3-venv && rm -rf /var/lib/apt/lists/*
COPY pyproject.toml /tmp/p/pyproject.toml
RUN python3 -c "import tomllib; print('\n'.join(tomllib.load(open('/tmp/p/pyproject.toml','rb'))['project']['dependencies']))" > /tmp/p/r.txt && python3 -m venv /opt/ff && /opt/ff/bin/pip install -q -r /tmp/p/r.txt
