CREATE TABLE work_locks (
    "instance_id" TEXT NOT NULL PRIMARY KEY,
    "locked" BOOLEAN NOT NULL,
    "remaining" INTEGER
);
