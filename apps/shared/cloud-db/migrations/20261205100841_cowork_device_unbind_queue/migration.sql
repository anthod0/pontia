CREATE TABLE `cowork_device_unbind_queue` (
	`device_id` text NOT NULL,
	`user_id` text NOT NULL,
	CONSTRAINT `cowork_device_unbind_queue_pk` PRIMARY KEY(`device_id`, `user_id`)
);
